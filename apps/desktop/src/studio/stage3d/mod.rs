//! Full-window 3D Director Stage workspace state, gesture handling, dual-backend
//! GPU/CPU compositor bridge, MCP `stage_viewport` controller, and capture/export flows.
pub mod actions;
pub mod card;
pub mod compositor;
mod generation;
mod gpu;
mod gpu_buffers;
mod gpu_lines;
mod input;
pub mod pick;
mod shaders;
pub mod thumbs;
pub mod view;

pub use compositor::StageCompositor;

use super::Studio;
use paida_core::{
    canvas::{Id, Kind},
    imagery::RgbaImage,
    stage::{StageCaptureOptions, StageVideoOptions, resolve_scene_assets},
    stage3d::{
        AnimChannel, BoneId, EvaluatedFrame, Interpolation, LoadedGlb, StageOp, StageScene, Vec3,
        evaluate_frame, rig::solve_limb_ik,
    },
};
use paida_feature_stage3d::{StageAction, StageEditorState};
use paida_service::{StageViewport, StageViewportAction};
use rune::{FileDialogOptions, Key, KeyEvent, PhysicalKeyCode, TextEdit, Tx};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub enum DragState {
    Orbit {
        start_yaw: f32,
        start_pitch: f32,
    },
    Pan {
        start_target: [f32; 3],
    },
    MoveEntity {
        id: String,
        start_pos: [f32; 3],
        grab_world: Vec3,
        axis: Option<pick::GizmoAxis>,
    },
    RotateEntity {
        id: String,
        start_rot_y: f32,
    },
    ScaleEntity {
        id: String,
        start_scale: [f32; 3],
    },
    IkBone {
        actor_id: String,
        bone: BoneId,
        anchor_world: Vec3,
    },
    Plan2dEntity {
        id: String,
        start_pos: [f32; 3],
        px_per_m: f32,
    },
}

pub struct StageWorkspace {
    pub ui: StageEditorState,
    editor_scene_id: Option<String>,
    pub scene: Option<StageScene>,
    pub models_cache: HashMap<PathBuf, LoadedGlb>,
    pub bg_cache: Option<(u64, Option<PathBuf>, RgbaImage)>,
    pub thumbs: thumbs::StudioThumbCache,
    pub asset_search: TextEdit,
    pub outliner_search: TextEdit,
    pub pose_search: TextEdit,
    pub render_version: u64,
    pub view_version: u64,
    pub bg_version: u64,
    eval_cache: RefCell<Option<(u64, u32, Rc<EvaluatedFrame>)>>,
    shot_summary_cache: RefCell<Option<(u64, u32, Option<String>, String)>>,
    pub main_rect: Cell<[f32; 4]>,
    pub drag: Option<DragState>,
    pub pending_video_task: Option<Id>,
    proposal_sources: Option<generation::Sources>,
    pub dirty_gesture: bool,
    pub last_tick: Option<Instant>,
    pub play_accum: f32,
}

impl Default for StageWorkspace {
    fn default() -> Self {
        Self {
            ui: StageEditorState::default(),
            editor_scene_id: None,
            scene: None,
            models_cache: HashMap::new(),
            bg_cache: None,
            thumbs: thumbs::StudioThumbCache::default(),
            asset_search: TextEdit::new(""),
            outliner_search: TextEdit::new(""),
            pose_search: TextEdit::new(""),
            render_version: 1,
            view_version: 1,
            bg_version: 1,
            eval_cache: RefCell::new(None),
            shot_summary_cache: RefCell::new(None),
            main_rect: Cell::new([0.0, 0.0, 900.0, 560.0]),
            drag: None,
            pending_video_task: None,
            proposal_sources: None,
            dirty_gesture: false,
            last_tick: None,
            play_accum: 0.0,
        }
    }
}

impl StageWorkspace {
    pub fn is_open(&self) -> bool {
        self.ui.is_open()
    }

    pub fn owns_keys(&self) -> bool {
        self.ui.is_open()
    }

    pub fn search_focused(&self) -> bool {
        self.asset_search.focused || self.outliner_search.focused || self.pose_search.focused
    }

    pub fn blur_searches(&mut self) {
        self.asset_search.focused = false;
        self.outliner_search.focused = false;
        self.pose_search.focused = false;
    }

    /// Bump BOTH scene geometry version and director viewport version.
    pub fn bump(&mut self) {
        self.render_version = self.render_version.wrapping_add(1);
        self.view_version = self.view_version.wrapping_add(1);
    }

    /// Bump ONLY director viewport camera/gizmo version (skips PiP re-render and GPU mesh rebuild!).
    pub fn bump_view(&mut self) {
        self.view_version = self.view_version.wrapping_add(1);
    }

    /// Returns a cached `EvaluatedFrame` for the current `(render_version, current_frame)`
    /// so UI overlays, inspector, and GPU/CPU compositor never evaluate the rig twice per frame.
    pub fn eval_frame(&self) -> Option<Rc<EvaluatedFrame>> {
        let scene = self.scene.as_ref()?;
        let frame = self.ui.current_frame;
        let ver = self.render_version;
        if let Some((cv, cf, ref cached)) = *self.eval_cache.borrow()
            && cv == ver
            && cf == frame
        {
            return Some(Rc::clone(cached));
        }
        let evaluated = Rc::new(evaluate_frame(scene, frame));
        *self.eval_cache.borrow_mut() = Some((ver, frame, Rc::clone(&evaluated)));
        Some(evaluated)
    }

    /// Memoized shot summary (`景别 · 角度 · 焦距`) keyed by `(render_version, frame, camera_id)`
    /// so interactive orbit/pan/zoom skips `describe_shot` 100% of the time.
    pub fn shot_summary(&self) -> String {
        let Some(scene) = self.scene.as_ref() else {
            return String::new();
        };
        let ver = self.render_version;
        let frame = self.ui.current_frame;
        let cam_id = self.ui.active_camera_id.as_deref();
        if let Some((cv, cf, ref cc, ref cached)) = *self.shot_summary_cache.borrow()
            && cv == ver
            && cf == frame
            && cc.as_deref() == cam_id
        {
            return cached.clone();
        }
        let Some(eval) = self.eval_frame() else {
            return String::new();
        };
        let shot = paida_core::stage3d::describe_shot(scene, &eval, cam_id, None);
        let text = format!(
            "{} · {} · {}mm",
            shot.shot_scale, shot.camera_angle, shot.focal_mm
        );
        *self.shot_summary_cache.borrow_mut() =
            Some((ver, frame, cam_id.map(str::to_owned), text.clone()));
        text
    }

    pub fn set_notice(&mut self, msg: impl Into<String>) {
        self.ui.notice = Some(msg.into());
    }
}

impl Studio {
    pub(super) fn stage_open(&mut self, node_id: Id) {
        if let Err(error) = self.try_open_stage(node_id) {
            if self.stage3d.is_open() {
                self.stage3d.set_notice(error);
            } else {
                self.session.jobs.note(error);
            }
        }
    }

    fn try_open_stage(&mut self, node_id: Id) -> Result<(), String> {
        let load = |s: &Self| {
            s.session
                .stage_load(node_id)
                .map_err(|e| format!("无法打开 3D 导演台：{e}"))
        };
        let scene = if self.stage3d.ui.open_node_id == Some(node_id) {
            self.save_open_stage()?;
            load(self)?
        } else {
            let scene = load(self)?;
            self.save_open_stage()?;
            scene
        };
        // A per-scene selection or a photo tray must never carry references
        // from another stage, even when two templates reuse actor IDs.
        if self.stage3d.editor_scene_id.as_deref() != Some(scene.id.as_str()) {
            self.stage3d.ui = StageEditorState::default();
            self.stage3d.editor_scene_id = Some(scene.id.clone());
            self.stage3d.asset_search = TextEdit::new("");
            self.stage3d.outliner_search = TextEdit::new("");
            self.stage3d.pose_search = TextEdit::new("");
            self.stage3d.thumbs.clear();
        }
        self.stage3d.blur_searches();
        self.stage3d.proposal_sources = None;
        self.stage3d
            .ui
            .open(node_id, scene.active_camera_id.clone());
        self.stage3d.ui.show_grid = scene.environment.ground_visible;
        self.stage3d.ui.show_labels = scene.environment.show_labels;
        self.stage3d.ui.show_skeleton = scene.environment.show_skeleton;
        self.stage3d.ui.current_frame = scene.timeline.start_frame;
        self.stage3d.scene = Some(scene);
        self.stage3d.drag = None;
        self.stage3d.last_tick = None;
        self.stage3d.play_accum = 0.0;
        self.stage_sync_assets();
        self.stage3d.bump();
        Ok(())
    }

    pub(super) fn stage_close(&mut self) {
        // A failed save leaves both the working scene and its error visible.
        let _ = self.try_close_stage();
    }

    fn try_close_stage(&mut self) -> Result<(), String> {
        self.save_open_stage()?;
        self.release_stage_view();
        Ok(())
    }

    fn release_stage_view(&mut self) {
        self.stage3d.proposal_sources = None;
        self.stage3d.ui.close();
        self.stage3d.scene = None;
        self.stage3d.models_cache.clear();
        self.stage3d.bg_cache = None;
        self.stage3d.thumbs.clear();
        self.stage3d.eval_cache.borrow_mut().take();
        self.stage3d.shot_summary_cache.borrow_mut().take();
        self.stage3d.drag = None;
        self.stage3d.last_tick = None;
        self.stage3d.bump();
    }

    pub(super) fn stage_sync_assets(&mut self) {
        let Some(scene) = self.stage3d.scene.as_ref() else {
            return;
        };
        let (glbs, bg) = resolve_scene_assets(&self.session.root, &self.session.board, scene);
        self.stage3d.models_cache = glbs;
        let bg_key = scene
            .environment
            .bg_source_node
            .and_then(|nid| self.session.board.get(nid))
            .and_then(|n| n.image.clone())
            .or_else(|| scene.environment.bg_image.clone());
        match bg {
            Some(img) => {
                let same = self
                    .stage3d
                    .bg_cache
                    .as_ref()
                    .is_some_and(|(_, k, _)| *k == bg_key);
                if !same {
                    self.stage3d.bg_version = self.stage3d.bg_version.wrapping_add(1);
                    self.stage3d.bg_cache = Some((self.stage3d.bg_version, bg_key, img));
                }
            }
            None => {
                self.stage3d.bg_cache = None;
            }
        }
    }

    fn replay_stage_edit(&mut self, redo: bool) {
        if self.stage_flush_pending().is_err() {
            return;
        }
        let result = if redo {
            self.session.try_redo()
        } else {
            self.session.try_undo()
        };
        match result {
            Ok(true) => self.stage_reload_if_open(),
            Ok(false) => {}
            Err(message) => self.stage3d.set_notice(message),
        }
    }

    pub(super) fn stage_reload_if_open(&mut self) {
        let Some(nid) = self.stage3d.ui.open_node_id else {
            return;
        };
        if self
            .session
            .board
            .get(nid)
            .is_none_or(|n| n.kind != Kind::Stage3D)
        {
            // The initiating edit was flushed before the canvas changed.
            self.release_stage_view();
            return;
        }
        let scene = match self.session.stage_load(nid) {
            Ok(scene) => scene,
            Err(error) => {
                self.stage3d
                    .set_notice(format!("无法重新读取片场：{error}"));
                return;
            }
        };
        self.stage3d.ui.active_camera_id = scene.active_camera_id.clone();
        self.stage3d.ui.show_grid = scene.environment.ground_visible;
        self.stage3d.ui.show_labels = scene.environment.show_labels;
        self.stage3d.ui.show_skeleton = scene.environment.show_skeleton;
        self.stage3d.ui.current_frame = self
            .stage3d
            .ui
            .current_frame
            .clamp(scene.timeline.start_frame, scene.timeline.end_frame);
        self.stage3d.scene = Some(scene);
        self.stage3d.dirty_gesture = false;
        self.stage3d.drag = None;
        self.stage_sync_assets();
        self.stage3d.bump();
    }

    /// Finish a gesture before another command can replace its scene. Do not
    /// clear the working copy on failure: the user can fix storage and retry.
    pub(super) fn stage_flush_pending(&mut self) -> Result<(), String> {
        if !self.stage3d.dirty_gesture {
            return Ok(());
        }
        let result = self.save_pending_stage();
        if let Err(error) = &result {
            self.stage3d.set_notice(error.clone());
        }
        result
    }

    fn save_pending_stage(&mut self) -> Result<(), String> {
        let nid = self
            .stage3d
            .ui
            .open_node_id
            .ok_or("找不到正在编辑的导演台")?;
        let scene = self.stage3d.scene.as_ref().ok_or("找不到正在编辑的片场")?;
        let target = self.session.node(nid)?.stage.as_ref();
        if target.is_none_or(|r| r.stage_id != scene.id) {
            return Err("片场已更换，未覆盖其他场景".into());
        }
        self.session
            .stage_save_scene(nid, scene.clone())
            .map_err(|e| format!("保存失败：{e}"))?;
        self.stage3d.dirty_gesture = false;
        self.stage3d.drag = None;
        self.stage3d.bump();
        Ok(())
    }

    fn stage_finish_drag(&mut self, cancelled: bool) {
        if self.stage3d.drag.take().is_none() || !self.stage3d.dirty_gesture {
            return;
        }
        if cancelled {
            self.stage_reload_if_open();
        } else {
            let _ = self.stage_flush_pending();
        }
    }

    pub(super) fn stage_apply_ops(&mut self, ops: &[StageOp], override_measured: bool) {
        let Some(nid) = self.stage3d.ui.open_node_id else {
            return;
        };
        if self.stage_flush_pending().is_err() {
            return;
        }
        match self.session.stage_apply(nid, ops, override_measured) {
            Ok(report) => {
                if !report.skipped_measured.is_empty() {
                    self.stage3d.set_notice(format!(
                        "已应用 {} 项；已保护 {} 项实测几何",
                        report.applied,
                        report.skipped_measured.len()
                    ));
                } else {
                    self.stage3d.ui.notice = None;
                }
                if let Some(created) = report.created_ids.last() {
                    self.stage3d.ui.select_entity(Some(created.clone()));
                }
                self.stage_reload_if_open();
            }
            Err(e) => self.stage3d.set_notice(e),
        }
    }

    pub(super) fn stage_capture_now(&mut self) {
        let Some(nid) = self.stage3d.ui.open_node_id else {
            return;
        };
        if self.stage_flush_pending().is_err() {
            return;
        }
        let opts = StageCaptureOptions {
            camera_id: self.stage3d.ui.active_camera_id.clone(),
            all_cameras: self.stage3d.ui.capture_all_cameras,
            frame: self.stage3d.ui.current_frame,
            width: None,
            height: None,
            include_depth: self.stage3d.ui.include_depth,
            show_labels: self.stage3d.ui.show_labels,
        };
        match self.session.stage_capture(nid, opts) {
            Ok(res) => {
                let count = res.created_nodes.len();
                let cam_name = self
                    .stage3d
                    .scene
                    .as_ref()
                    .and_then(|sc| {
                        self.stage3d
                            .ui
                            .active_camera_id
                            .as_deref()
                            .and_then(|id| sc.cameras.iter().find(|c| c.id == id))
                            .or_else(|| sc.cameras.first())
                    })
                    .map_or_else(|| "机位 1".to_owned(), |c| c.name.clone());
                for &created_id in &res.created_nodes {
                    if let Some(n) = self.session.board.get(created_id)
                        && let Some(ref img_rel) = n.image
                    {
                        let next_id = self.stage3d.ui.shot_tray.len() as u64 + 1;
                        self.stage3d.ui.shot_tray.insert(
                            0,
                            paida_feature_stage3d::TrayShot {
                                id: next_id,
                                node_id: created_id,
                                title: n.title.clone(),
                                camera_name: res.history_entries.iter()
                                    .find(|entry| entry.node_id == Some(created_id))
                                    .map(|entry| entry.camera_name.clone())
                                    .unwrap_or_else(|| cam_name.clone()),
                                file: img_rel.clone(),
                                selected: true,
                            },
                        );
                    }
                }
                let depth_note = if res.depth_nodes.is_empty() {
                    ""
                } else {
                    "（含深度图）"
                };
                let msg = format!("已拍摄 {count} 张构图到画布并归档至镜头素材{depth_note}");
                self.stage3d.set_notice(msg.clone());
                self.session.jobs.note(msg);
            }
            Err(e) => self.stage3d.set_notice(format!("拍照失败：{e}")),
        }
    }

    pub(super) fn stage_export_video_now(&mut self) {
        let Some(nid) = self.stage3d.ui.open_node_id else {
            return;
        };
        if self.stage_flush_pending().is_err() {
            return;
        }
        let opts = StageVideoOptions {
            camera_id: self.stage3d.ui.active_camera_id.clone(),
            use_shot_cuts: self.stage3d.ui.use_shot_cuts,
            start_frame: None,
            end_frame: None,
            fps: None,
            width: None,
            height: None,
            target_video_node: None,
        };
        match self.session.stage_render_video(nid, opts) {
            Ok(task_id) => {
                self.stage3d.pending_video_task = Some(task_id);
                self.stage3d.set_notice("正在后台导出预演视频…");
            }
            Err(e) => self.stage3d.set_notice(format!("导出失败：{e}")),
        }
    }

    pub(super) fn stage_import_glb_dialog(&mut self, tx: &mut Tx) {
        let project = self.session.root.clone();
        let target = self.stage3d.ui.open_node_id;
        let options = FileDialogOptions {
            title: "导入 3D 模型 (.glb)".into(),
            filters: vec![("3D 模型 (GLB)".into(), vec!["glb".into()])],
            ..Default::default()
        };
        tx.open_files(options, move |s: &mut Studio, res, tx| {
            if s.project_transition_pending()
                || s.session.root != project
                || s.stage3d.ui.open_node_id != target
            {
                return;
            }
            let Ok(Some(paths)) = res else { return };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            match s.session.stage_import_model_file(&path) {
                Ok(asset) => {
                    s.stage3d.set_notice(format!(
                        "已导入共享 3D 模型「{}」（{} 三角面）",
                        asset.name, asset.triangles
                    ));
                    if s.stage3d.is_open() {
                        s.stage_apply_ops(
                            &[StageOp::AddProp {
                                id: None,
                                name: asset.name.clone(),
                                shape: paida_core::stage3d::PropShape::GlbModel,
                                dimensions: Some([
                                    (asset.bounds_max[0] - asset.bounds_min[0]).clamp(0.2, 10.0),
                                    (asset.bounds_max[1] - asset.bounds_min[1]).clamp(0.2, 10.0),
                                    (asset.bounds_max[2] - asset.bounds_min[2]).clamp(0.2, 10.0),
                                ]),
                                position: [0.0, 0.0, 0.0],
                                rotation_deg: [0.0, 0.0, 0.0],
                                source: paida_core::stage3d::GeometrySource::Manual,
                                model_asset: Some(asset.file),
                                material_node: None,
                                material_label: None,
                            }],
                            false,
                        );
                    }
                    tx.instant();
                }
                Err(e) => {
                    s.stage3d.set_notice(format!("导入 GLB 失败：{e}"));
                    tx.instant();
                }
            }
        });
    }

    pub(super) fn stage_poll(&mut self, tx: &mut Tx) -> bool {
        if let Some(tid) = self.stage3d.pending_video_task
            && let Some(rec) = self.session.jobs.receipt(tid)
            && rec.status != "running"
        {
            self.stage3d.pending_video_task = None;
            let msg = if rec.status == "completed" {
                "3D 预演视频已导出到画布".to_owned()
            } else {
                format!("预演导出结束：{}", rec.message)
            };
            self.stage3d.set_notice(msg);
            return true;
        }
        if !self.stage3d.is_open() {
            return false;
        }

        let now = Instant::now();
        let dt = self.stage3d.last_tick.map_or(0.016, |prev| {
            now.saturating_duration_since(prev).as_secs_f32().min(0.1)
        });
        self.stage3d.last_tick = Some(now);
        let mut changed = false;

        // 1. Timeline playback
        if self.stage3d.ui.playing
            && let Some(scene) = self.stage3d.scene.as_ref()
        {
            let fps = scene.timeline.fps.max(12) as f32;
            let start = scene.timeline.start_frame;
            let end = scene.timeline.end_frame;
            self.stage3d.play_accum += dt * fps;
            let steps = self.stage3d.play_accum.floor() as u32;
            if steps > 0 {
                self.stage3d.play_accum -= steps as f32;
                for _ in 0..steps.min(4) {
                    self.stage3d.ui.advance_frame(start, end);
                }
                self.stage3d.bump();
                changed = true;
            }
            if self.stage3d.ui.playing {
                tx.wake_after(Duration::from_millis(16));
            }
        }

        // 2. WASD+QE free roaming camera
        if self.stage3d.ui.roam.any() {
            let axes = self.stage3d.ui.roam.axes();
            if let Some(scene) = self.stage3d.scene.as_mut() {
                let speed = 3.6 * dt;
                let yaw = scene.director_view.yaw_deg.to_radians();
                let fwd = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
                let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
                let delta = right * (axes[0] * speed)
                    + Vec3::new(0.0, axes[1] * speed, 0.0)
                    + fwd * (axes[2] * speed);
                scene.director_view.target[0] += delta.x;
                scene.director_view.target[1] =
                    (scene.director_view.target[1] + delta.y).clamp(0.1, 20.0);
                scene.director_view.target[2] += delta.z;
                self.stage3d.dirty_gesture = true;
                self.stage3d.bump_view();
                changed = true;
            }
            tx.wake_after(Duration::from_millis(16));
        }

        changed
    }

    /// Handles desktop-connected `stage_viewport` Display commands over MCP/HTTP.
    pub(super) fn external_stage_viewport(&mut self, cmd: StageViewport) -> paida_service::Output {
        use StageViewportAction::*;
        if !matches!(cmd.action, Open) {
            if cmd.node_id.is_some() && cmd.node_id != self.stage3d.ui.open_node_id {
                return Err("指定的 3D 导演台不是当前打开的节点".into());
            }
            if !matches!(cmd.action, Status) && !self.stage3d.is_open() {
                return Err("请先打开 3D 导演台".into());
            }
        }
        match cmd.action {
            Status => {}
            Open => {
                let id = cmd
                    .node_id
                    .or_else(|| self.session.selected.first().copied())
                    .ok_or("请指定要打开的 3D 导演台节点编号")?;
                let mode = cmd
                    .view_mode
                    .as_deref()
                    .map(|raw| {
                        paida_feature_stage3d::ViewMode::parse(raw)
                            .ok_or("view_mode 需为 director3d、camera 或 plan2d")
                    })
                    .transpose()?;
                self.try_open_stage(id)?;
                if let Some(parsed) = mode {
                    self.stage3d.ui.view_mode = parsed;
                    self.stage3d.bump();
                }
            }
            Close => self.try_close_stage()?,
            ViewMode => {
                let raw = cmd.view_mode.as_deref().ok_or("缺少 view_mode 参数")?;
                let parsed = paida_feature_stage3d::ViewMode::parse(raw)
                    .ok_or("view_mode 需为 director3d、camera 或 plan2d")?;
                self.stage3d.ui.view_mode = parsed;
                self.stage3d.bump();
            }
            Select => {
                if let Some(id) = cmd.entity_id.as_deref() {
                    self.stage_focus_point(id)?;
                }
                self.stage3d.ui.select_entity(cmd.entity_id);
                self.stage3d.bump();
            }
            Focus => {
                let id = cmd
                    .entity_id
                    .as_deref()
                    .or(self.stage3d.ui.selected_entity.as_deref())
                    .ok_or("请指定或选中一个角色、道具或机位")?;
                let target = self.stage_focus_point(id)?;
                let scene = self.stage3d.scene.as_mut().ok_or("找不到当前片场")?;
                scene.director_view.target = target.to_array();
                self.stage3d.dirty_gesture = true;
                self.stage3d.bump_view();
            }
            Seek => {
                let frame = cmd.frame.ok_or("缺少 frame 参数")?;
                if let Some(scene) = self.stage3d.scene.as_ref() {
                    self.stage3d.ui.set_frame(
                        frame,
                        scene.timeline.start_frame,
                        scene.timeline.end_frame,
                    );
                    self.stage3d.bump();
                }
            }
            Play => {
                self.stage3d.ui.playing = true;
                self.stage3d.ui.timeline_open = true;
                self.stage3d.last_tick = Some(Instant::now());
            }
            Pause => {
                self.stage3d.ui.playing = false;
            }
        }
        Ok(json!({
            "revision": self.session.revision,
            "open": self.stage3d.is_open(),
            "node_id": self.stage3d.ui.open_node_id,
            "view_mode": format!("{:?}", self.stage3d.ui.view_mode),
            "tool": format!("{:?}", self.stage3d.ui.tool),
            "selected_entity": self.stage3d.ui.selected_entity,
            "frame": self.stage3d.ui.current_frame,
            "playing": self.stage3d.ui.playing,
        }))
    }

    fn stage_focus_point(&self, entity: &str) -> Result<Vec3, String> {
        let scene = self.stage3d.scene.as_ref().ok_or("找不到当前片场")?;
        pick::entity_focus_point(scene, self.stage3d.ui.current_frame, entity)
            .ok_or_else(|| "当前片场没有该角色、道具或机位".to_owned())
    }

    pub fn stage_is_open(&self) -> bool {
        self.stage3d.is_open()
    }

    pub fn stage_versions(&self) -> (u64, u64) {
        (self.stage3d.render_version, self.stage3d.view_version)
    }

    pub fn stage_orbit_yaw(&mut self, yaw_deg: f32) {
        if let Some(sc) = self.stage3d.scene.as_mut() {
            sc.director_view.yaw_deg = yaw_deg;
            self.stage3d.bump_view();
        }
    }
}

#[cfg(test)]
mod viewport_tests;
