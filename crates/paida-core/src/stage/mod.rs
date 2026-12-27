//! Portable 3D Director Stage persistence, shared 3D model asset library,
//! copy-on-fork node duplication, immutable snapshots, and capture history.
pub mod capture;
mod fork;
mod portable;
pub use capture::{
    GuideFrame, GuidePlan, StageCaptureOptions, StageCaptureResult, StageVideoOptions,
    StageVideoResult,
};
pub(crate) use portable::StageCopy;

use crate::{
    Session,
    canvas::{Board, Id, Kind, Point},
    generation::sha256_hex,
    project::{self, MEDIA, checked_subdir, contained, uid},
    session::{Change, Result},
};
use image::{DynamicImage, RgbaImage};
use paida_stage3d::{
    ApplyReport, BoundRef, LoadedGlb, MAX_GLB_BYTES, RenderOptions, StageHistoryEntry,
    StageHistoryKind, StageModelAsset, StageOp, StageScene, StageSnapshot, apply_ops,
    load_glb_bytes, render_frame_with_assets,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const STAGES_DIR: &str = "episodes/ep01/stages";
pub const MODELS_DIR: &str = "library/models";
const MODELS_INDEX: &str = "library/models/index.json";
const MAX_STAGE_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_HISTORY_ENTRIES: usize = 200;

/// Portable reference stored on a `Kind::Stage3D` canvas node.
/// The scene JSON lives under `episodes/ep01/stages/<stage_id>/scene.json`
/// while binary `.glb` assets live in the project-shared `library/models/`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageRef {
    pub stage_id: String,
    #[serde(default, with = "crate::project::paths::optional")]
    pub poster: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_camera: Option<String>,
    #[serde(default)]
    pub camera_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_snapshot: Option<String>,
}

impl StageRef {
    pub fn valid(&self) -> bool {
        if !is_safe_stage_id(&self.stage_id) {
            return false;
        }
        if let Some(snap) = &self.latest_snapshot
            && !is_safe_stage_id(snap)
        {
            return false;
        }
        if let Some(poster) = &self.poster {
            if !contained(poster) {
                return false;
            }
            if !poster.starts_with(STAGES_DIR) && !poster.starts_with(MEDIA) {
                return false;
            }
            let ext = poster
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                return false;
            }
        }
        true
    }
}

pub fn is_safe_stage_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub fn stage_dir(stage_id: &str) -> PathBuf {
    Path::new(STAGES_DIR).join(stage_id)
}

pub fn stage_scene_rel(stage_id: &str) -> PathBuf {
    stage_dir(stage_id).join("scene.json")
}

pub fn stage_history_rel(stage_id: &str) -> PathBuf {
    stage_dir(stage_id).join("history.json")
}

pub fn stage_snapshot_rel(stage_id: &str, snapshot_id: &str) -> PathBuf {
    stage_dir(stage_id)
        .join("snapshots")
        .join(format!("{snapshot_id}.json"))
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub(crate) fn check_safe_existing_file(root: &Path, rel: &Path) -> Result<Option<PathBuf>> {
    if !contained(rel) {
        return Err("路径超出项目目录".into());
    }
    let canonical_root = fs::canonicalize(root).map_err(|_| "项目根目录不可访问")?;
    let mut cur = root.to_path_buf();
    let comps: Vec<_> = rel.components().collect();
    for (idx, part) in comps.iter().enumerate() {
        cur.push(part);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err("项目资产路径包含符号链接".into());
                }
                let is_last = idx + 1 == comps.len();
                if is_last && !meta.is_file() {
                    return Err("无效的资产文件类型".into());
                }
                if !is_last && !meta.is_dir() {
                    return Err("无效的资产目录结构".into());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("无法检查项目资产路径".into()),
        }
    }
    let canonical = fs::canonicalize(&cur).map_err(|_| "无法解析资产路径")?;
    if !canonical.starts_with(&canonical_root) {
        return Err("资产路径超出项目根目录".into());
    }
    Ok(Some(canonical))
}

pub(crate) fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut f = File::open(path).map_err(|_| "无法读取项目文件")?;
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = f.read(&mut buf).map_err(|_| "读取项目文件失败")?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > limit {
            return Err("项目文件超过大小上限".into());
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

pub(crate) fn atomic_write_bytes(root: &Path, rel: &Path, bytes: &[u8]) -> Result<()> {
    if !contained(rel) {
        return Err("写入路径超出项目目录".into());
    }
    if let Some(parent) = rel.parent()
        && !parent.as_os_str().is_empty()
    {
        checked_subdir(root, parent).map_err(|_| "项目目录包含外部链接或无法创建")?;
    }
    let dest = root.join(rel);
    if let Ok(meta) = fs::symlink_metadata(&dest)
        && (meta.file_type().is_symlink() || meta.is_dir())
    {
        return Err("目标路径类型无效".into());
    }
    let tmp = dest.with_extension(format!("tmp-{}", uid()));
    let mut f = File::create_new(&tmp).map_err(|_| "无法创建临时文件")?;
    let write_res = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
        return Err("写入片场文件失败".into());
    }
    if fs::rename(&tmp, &dest).is_err() {
        let _ = fs::remove_file(&tmp);
        return Err("提交片场文件失败".into());
    }
    Ok(())
}

pub fn load_stage_scene_file(root: &Path, stage_id: &str) -> Result<StageScene> {
    if !is_safe_stage_id(stage_id) {
        return Err("无效的片场编号".into());
    }
    let rel = stage_scene_rel(stage_id);
    let full = check_safe_existing_file(root, &rel)?.ok_or("找不到片场场景文件")?;
    let raw = read_bounded(&full, MAX_STAGE_JSON_BYTES)?;
    let scene: StageScene = serde_json::from_slice(&raw).map_err(|_| "片场场景数据损坏")?;
    if scene.id != stage_id {
        return Err("片场与节点编号不匹配".into());
    }
    scene.validate()?;
    Ok(scene)
}

pub(crate) fn save_stage_scene_file(root: &Path, stage_id: &str, scene: &StageScene) -> Result<()> {
    if !is_safe_stage_id(stage_id) {
        return Err("无效的片场编号".into());
    }
    scene.validate()?;
    let bytes = serde_json::to_vec_pretty(scene).map_err(|_| "无法序列化片场场景")?;
    if bytes.len() > MAX_STAGE_JSON_BYTES {
        return Err("片场场景数据超过大小上限".into());
    }
    atomic_write_bytes(root, &stage_scene_rel(stage_id), &bytes)
}

pub fn load_stage_history_file(root: &Path, stage_id: &str) -> Result<Vec<StageHistoryEntry>> {
    if !is_safe_stage_id(stage_id) {
        return Err("无效的片场编号".into());
    }
    let rel = stage_history_rel(stage_id);
    let Some(full) = check_safe_existing_file(root, &rel)? else {
        return Ok(Vec::new());
    };
    let raw = read_bounded(&full, MAX_STAGE_JSON_BYTES)?;
    serde_json::from_slice(&raw).map_err(|_| "片场历史记录损坏".into())
}

pub(crate) fn save_stage_history_file(
    root: &Path,
    stage_id: &str,
    entries: &[StageHistoryEntry],
) -> Result<()> {
    if !is_safe_stage_id(stage_id) {
        return Err("无效的片场编号".into());
    }
    let trimmed = if entries.len() > MAX_HISTORY_ENTRIES {
        &entries[entries.len() - MAX_HISTORY_ENTRIES..]
    } else {
        entries
    };
    let bytes = serde_json::to_vec_pretty(trimmed).map_err(|_| "无法序列化片场历史")?;
    atomic_write_bytes(root, &stage_history_rel(stage_id), &bytes)
}

pub(crate) fn load_model_index(root: &Path) -> Result<Vec<StageModelAsset>> {
    let rel = Path::new(MODELS_INDEX);
    let Some(full) = check_safe_existing_file(root, rel)? else {
        return Ok(Vec::new());
    };
    let raw = read_bounded(&full, MAX_STAGE_JSON_BYTES)?;
    serde_json::from_slice(&raw).map_err(|_| "3D 资产索引损坏".into())
}

fn save_model_index(root: &Path, items: &[StageModelAsset]) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(items).map_err(|_| "无法序列化 3D 资产索引")?;
    atomic_write_bytes(root, Path::new(MODELS_INDEX), &bytes)
}

pub fn resolve_scene_assets(
    root: &Path,
    board: &Board,
    scene: &StageScene,
) -> (HashMap<PathBuf, LoadedGlb>, Option<RgbaImage>) {
    let mut glb_assets = HashMap::new();
    let mut wanted: BTreeSet<PathBuf> = BTreeSet::new();
    for actor in &scene.actors {
        if let Some(rel) = &actor.model_asset {
            wanted.insert(rel.clone());
        }
    }
    for prop in &scene.props {
        if let Some(rel) = &prop.model_asset {
            wanted.insert(rel.clone());
        }
    }
    for rel in wanted {
        if !rel.starts_with(MODELS_DIR) {
            continue;
        }
        if let Ok(Some(full)) = check_safe_existing_file(root, &rel)
            && let Ok(bytes) = read_bounded(&full, MAX_GLB_BYTES as usize)
            && let Ok(loaded) = load_glb_bytes(&bytes)
        {
            glb_assets.insert(rel, loaded);
        }
    }
    let bg_rel = scene
        .environment
        .bg_source_node
        .and_then(|nid| board.get(nid))
        .and_then(|n| n.image.clone())
        .or_else(|| scene.environment.bg_image.clone());
    let bg_image = bg_rel.and_then(|rel| {
        let full = check_safe_existing_file(root, &rel).ok()??;
        crate::imagery::load(&full).ok()
    });
    (glb_assets, bg_image)
}

pub(crate) fn render_stage_poster(
    root: &Path,
    board: &Board,
    stage_id: &str,
    scene: &StageScene,
) -> Result<PathBuf> {
    let (glbs, bg) = resolve_scene_assets(root, board, scene);
    let out = render_frame_with_assets(
        scene,
        &RenderOptions {
            width: 512,
            height: 288,
            frame: scene.timeline.start_frame,
            camera_id: scene.active_camera_id.clone(),
            use_director_view: scene.active_camera_id.is_none(),
            selected_id: None,
            show_grid: scene.environment.ground_visible,
            show_overlays: false,
            show_cameras: false,
            low_lod: false,
        },
        &glbs,
        bg.as_ref(),
    );
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(out.rgba)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|_| "片场缩略图编码失败")?;
    // The undo stack and in-flight project copies may still refer to the
    // previous image. Share identical frames without invalidating older ones.
    let rel = stage_dir(stage_id).join(format!("poster-{}.png", sha256_hex(&png)));
    let same = check_safe_existing_file(root, &rel)?
        .is_some_and(|path| read_bounded(&path, png.len()).is_ok_and(|bytes| bytes == png));
    if !same {
        atomic_write_bytes(root, &rel, &png)?;
    }
    Ok(rel)
}

pub(crate) fn build_template_scene(stage_id: String, template: Option<&str>) -> StageScene {
    let mut scene = StageScene {
        id: stage_id,
        ..StageScene::default()
    };
    match template.unwrap_or("blank") {
        "dialogue" | "two_shot" => {
            scene.actors.clear();
            let _ = apply_ops(
                &mut scene,
                &[
                    StageOp::AddActor {
                        id: Some("actor-1".into()),
                        name: "角色 A".into(),
                        preset: paida_stage3d::ActorPreset::AdultFemale,
                        position: [-1.1, 0.0, 0.0],
                        rotation_deg: [0.0, 82.0, 0.0],
                        color_index: Some(0),
                        character_node: None,
                        outfit_label: None,
                        pose_preset: Some("stand".into()),
                    },
                    StageOp::AddActor {
                        id: Some("actor-2".into()),
                        name: "角色 B".into(),
                        preset: paida_stage3d::ActorPreset::AdultMale,
                        position: [1.1, 0.0, 0.0],
                        rotation_deg: [0.0, -82.0, 0.0],
                        color_index: Some(1),
                        character_node: None,
                        outfit_label: None,
                        pose_preset: Some("talk".into()),
                    },
                    StageOp::ApplyCameraPreset {
                        camera_id: Some("cam-1".into()),
                        preset_id: "ots_left".into(),
                        focus_actor: Some("actor-2".into()),
                    },
                ],
                false,
            );
        }
        "office" | "room" => {
            scene.actors.clear();
            let _ = apply_ops(
                &mut scene,
                &[
                    StageOp::SetCalibrationRoom {
                        width_m: 6.4,
                        depth_m: 4.8,
                        height_m: 3.0,
                        source: paida_stage3d::GeometrySource::Inferred,
                    },
                    StageOp::AddProp {
                        id: Some("desk-1".into()),
                        name: "办公桌".into(),
                        shape: paida_stage3d::PropShape::Desk,
                        dimensions: Some([1.6, 0.76, 0.8]),
                        position: [0.0, 0.0, -0.6],
                        rotation_deg: [0.0, 0.0, 0.0],
                        source: paida_stage3d::GeometrySource::Inferred,
                        model_asset: None,
                        material_node: None,
                        material_label: None,
                    },
                    StageOp::AddProp {
                        id: Some("chair-1".into()),
                        name: "座椅".into(),
                        shape: paida_stage3d::PropShape::Chair,
                        dimensions: Some([0.55, 0.92, 0.55]),
                        position: [0.0, 0.0, -1.3],
                        rotation_deg: [0.0, 0.0, 0.0],
                        source: paida_stage3d::GeometrySource::Inferred,
                        model_asset: None,
                        material_node: None,
                        material_label: None,
                    },
                    StageOp::AddActor {
                        id: Some("actor-1".into()),
                        name: "主角".into(),
                        preset: paida_stage3d::ActorPreset::AdultFemale,
                        position: [0.0, 0.0, 0.6],
                        rotation_deg: [0.0, 180.0, 0.0],
                        color_index: Some(0),
                        character_node: None,
                        outfit_label: None,
                        pose_preset: Some("stand".into()),
                    },
                ],
                false,
            );
        }
        _ => {}
    }
    scene
}

fn collect_bound_refs(scene: &StageScene) -> Vec<BoundRef> {
    let mut out = Vec::new();
    for a in &scene.actors {
        if let Some(nid) = a.character_node {
            out.push(BoundRef {
                node_id: nid,
                role: "character".into(),
                entity_id: a.id.clone(),
                label: a.name.clone(),
            });
        }
    }
    for p in &scene.props {
        if let Some(nid) = p.material_node {
            out.push(BoundRef {
                node_id: nid,
                role: "material".into(),
                entity_id: p.id.clone(),
                label: p.name.clone(),
            });
        }
    }
    if let Some(nid) = scene.environment.bg_source_node {
        out.push(BoundRef {
            node_id: nid,
            role: "background".into(),
            entity_id: "environment".into(),
            label: "片场背景".into(),
        });
    }
    out
}

impl Session {
    fn require_writable_stage(&self) -> Result<()> {
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        Ok(())
    }

    pub fn stage_create(
        &mut self,
        pos: Point,
        title: Option<&str>,
        template: Option<&str>,
    ) -> Result<Id> {
        self.require_writable_stage()?;
        if !crate::session::valid(pos) || title.is_some_and(|text| text.len() > 512) {
            return Err("节点位置或文字超出范围".into());
        }
        if !matches!(template, None | Some("office" | "dialogue" | "blank")) {
            return Err("不支持的片场模板".into());
        }
        let stage_id = format!("stage-{}", uid());
        let mut scene = build_template_scene(stage_id.clone(), template);
        let label = title.unwrap_or("3D 导演台");
        scene.title = label.to_owned();
        save_stage_scene_file(&self.root, &stage_id, &scene)?;
        // A new blank drama stage has no composition to preview. The first
        // scene edit renders the poster through the regular stage save path.
        let poster = if self.keep_drama_card_size() && matches!(template, None | Some("blank")) {
            None
        } else {
            Some(render_stage_poster(
                &self.root,
                &self.board,
                &stage_id,
                &scene,
            )?)
        };
        let stage_ref = StageRef {
            stage_id,
            poster,
            active_camera: scene.active_camera_id.clone(),
            camera_count: scene.cameras.len() as u32,
            latest_snapshot: None,
        };
        let id = self.create_sized(
            Kind::Stage3D,
            pos,
            label,
            "",
            None,
            self.creative_size(Kind::Stage3D, None),
        )?;
        if let Some(node) = self.board.nodes.get_mut(&id) {
            node.stage = Some(stage_ref);
        }
        Ok(id)
    }

    pub fn stage_create_centered(&mut self, center: Point, template: Option<&str>) -> Result<Id> {
        let (pos, title) = self.centered_placement(Kind::Stage3D, center, "3D 导演台");
        self.stage_create(pos, Some(&title), template)
    }

    pub fn stage_load(&self, node_id: Id) -> Result<StageScene> {
        let node = self.node(node_id)?;
        if node.kind != Kind::Stage3D {
            return Err("目标节点不是 3D 导演台".into());
        }
        let stage = node.stage.as_ref().ok_or("3D 导演台缺少场景引用")?;
        load_stage_scene_file(&self.root, &stage.stage_id)
    }

    pub fn stage_save_scene(&mut self, node_id: Id, mut scene: StageScene) -> Result<StageRef> {
        self.require_writable_stage()?;
        let node = self.node(node_id)?;
        if node.kind != Kind::Stage3D {
            return Err("目标节点不是 3D 导演台".into());
        }
        let prev_ref = node.stage.clone().ok_or("3D 导演台缺少场景引用")?;
        let prev_scene = load_stage_scene_file(&self.root, &prev_ref.stage_id)?;
        scene.id = prev_ref.stage_id.clone();
        scene.validate()?;
        let poster = render_stage_poster(&self.root, &self.board, &prev_ref.stage_id, &scene)?;
        self.storage.stage_posters.insert(poster.clone());
        if let Some(old) = &prev_ref.poster
            && old.parent() == Some(stage_dir(&prev_ref.stage_id).as_path())
            && old
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|name| name.strip_prefix("poster-"))
                .and_then(|name| name.strip_suffix(".png"))
                .is_some_and(|digest| {
                    digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit())
                })
        {
            self.storage.stage_posters.insert(old.clone());
        }
        save_stage_scene_file(&self.root, &prev_ref.stage_id, &scene)?;
        let next_ref = StageRef {
            stage_id: prev_ref.stage_id.clone(),
            poster: Some(poster),
            active_camera: scene.active_camera_id.clone(),
            camera_count: scene.cameras.len() as u32,
            latest_snapshot: prev_ref.latest_snapshot.clone(),
        };
        if let Some(n) = self.board.nodes.get_mut(&node_id) {
            n.stage = Some(next_ref.clone());
        }
        self.record(Change::StageScene(
            node_id,
            Box::new(prev_scene),
            Box::new(prev_ref),
        ));
        Ok(next_ref)
    }

    pub fn stage_apply(
        &mut self,
        node_id: Id,
        ops: &[StageOp],
        override_measured: bool,
    ) -> Result<ApplyReport> {
        self.require_writable_stage()?;
        self.validate_stage_op_refs(ops)?;
        let mut scene = self.stage_load(node_id)?;
        let report = apply_ops(&mut scene, ops, override_measured)?;
        if report.applied > 0 {
            self.stage_save_scene(node_id, scene)?;
        }
        Ok(report)
    }

    fn validate_stage_op_refs(&self, ops: &[StageOp]) -> Result<()> {
        for op in ops {
            match op {
                StageOp::AddActor { character_node, .. } => {
                    if let Some(nid) = character_node {
                        self.node(*nid)?;
                    }
                }
                StageOp::UpdateActor {
                    character_node,
                    model_asset,
                    ..
                } => {
                    if let Some(nid) = character_node {
                        self.node(*nid)?;
                    }
                    if let Some(rel) = model_asset {
                        self.ensure_registered_model(rel)?;
                    }
                }
                StageOp::AddProp {
                    model_asset,
                    material_node,
                    ..
                } => {
                    if let Some(nid) = material_node {
                        self.node(*nid)?;
                    }
                    if let Some(rel) = model_asset {
                        self.ensure_registered_model(rel)?;
                    }
                }
                StageOp::UpdateProp { material_node, .. } => {
                    if let Some(nid) = material_node {
                        self.node(*nid)?;
                    }
                }
                StageOp::SetEnvironment {
                    bg_source_node,
                    bg_image,
                    ..
                } => {
                    if let Some(Some(nid)) = bg_source_node {
                        let n = self.node(*nid)?;
                        if n.image.is_none() {
                            return Err(format!("背景源节点 {nid} 没有图片"));
                        }
                    }
                    if let Some(Some(rel)) = bg_image
                        && (!rel.starts_with(MEDIA)
                            || check_safe_existing_file(&self.root, rel)?.is_none())
                    {
                        return Err("背景图片必须来自当前项目素材目录".into());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn ensure_registered_model(&self, rel: &Path) -> Result<()> {
        if !rel.starts_with(MODELS_DIR)
            || rel.extension().and_then(|s| s.to_str()) != Some("glb")
            || check_safe_existing_file(&self.root, rel)?.is_none()
            || !load_model_index(&self.root)?
                .iter()
                .any(|model| model.file == rel)
        {
            return Err("3D 模型必须先导入项目 library/models/ 资产库".into());
        }
        Ok(())
    }

    pub fn stage_import_model_bytes(
        &mut self,
        name: &str,
        bytes: &[u8],
    ) -> Result<StageModelAsset> {
        self.require_writable_stage()?;
        let clean_name = project::validate_title(if name.trim().is_empty() {
            "3D 模型"
        } else {
            name
        })?;
        let loaded = load_glb_bytes(bytes).map_err(|e| e.to_string())?;
        let digest = sha256_hex(bytes);
        let short = &digest[..16];
        let rel = Path::new(MODELS_DIR).join(format!("model-{short}.glb"));
        let mut index = load_model_index(&self.root)?;
        if index.iter().any(|m| m.file == rel && m.sha256 != digest) {
            return Err("模型路径已由其他模型占用".into());
        }
        // A previously registered model may have been lost or only partially
        // copied. Repair the content without giving existing users a second ID.
        let existing = index.iter().position(|m| m.sha256 == digest);
        let valid = check_safe_existing_file(&self.root, &rel)?
            .is_some_and(|path| read_bounded(&path, bytes.len()).is_ok_and(|data| data == bytes));
        if !valid {
            atomic_write_bytes(&self.root, &rel, bytes)?;
        }
        let asset = StageModelAsset {
            id: format!("mdl-{short}"),
            name: existing
                .map(|i| index[i].name.clone())
                .unwrap_or_else(|| clean_name.to_owned()),
            file: rel,
            sha256: digest,
            triangles: loaded.triangles,
            bounds_min: loaded.bounds_min,
            bounds_max: loaded.bounds_max,
            has_skeleton: loaded.has_skeleton,
        };
        if let Some(i) = existing {
            if index[i] == asset && !index[i + 1..].iter().any(|m| m.sha256 == asset.sha256) {
                return Ok(asset);
            }
            index.retain(|m| m.sha256 != asset.sha256);
            index.insert(i, asset.clone());
        } else {
            index.push(asset.clone());
        }
        save_model_index(&self.root, &index)?;
        Ok(asset)
    }

    pub fn stage_import_model_file(&mut self, path: &Path) -> Result<StageModelAsset> {
        self.require_writable_stage()?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext != "glb" {
            return Err("当前仅支持导入二进制 .glb 模型文件".into());
        }
        if !path.is_file() {
            return Err("请选择本地 .glb 模型文件".into());
        }
        let bytes = read_bounded(path, MAX_GLB_BYTES as usize)?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("3D 模型");
        self.stage_import_model_bytes(stem, &bytes)
    }

    pub fn stage_list_models(&self) -> Result<Vec<StageModelAsset>> {
        if self.root.as_os_str().is_empty() {
            return Ok(Vec::new());
        }
        load_model_index(&self.root)
    }

    pub fn stage_snapshot_save(
        &mut self,
        node_id: Id,
        camera_id: Option<String>,
        frame_range: [u32; 2],
    ) -> Result<StageSnapshot> {
        let snapshot = self.prepare_stage_snapshot(node_id, camera_id, frame_range)?;
        self.write_stage_snapshot(&snapshot)?;
        self.remember_stage_snapshot(node_id, &snapshot);
        Ok(snapshot)
    }

    fn prepare_stage_snapshot(
        &self,
        node_id: Id,
        camera_id: Option<String>,
        frame_range: [u32; 2],
    ) -> Result<StageSnapshot> {
        self.require_writable_stage()?;
        let mut scene = self.stage_load(node_id)?;
        let camera_id = camera_id.or_else(|| scene.active_camera_id.clone());
        if let Some(id) = &camera_id
            && !scene.cameras.iter().any(|c| &c.id == id)
        {
            return Err(format!("找不到机位 {id}"));
        }
        let bound_refs = collect_bound_refs(&scene);
        // Preserve the source ID as provenance only. The rendered file belongs
        // to this take even after the source node is replaced or deleted.
        let env = &mut scene.environment;
        if let Some(id) = env.bg_source_node.take() {
            env.bg_image = self
                .board
                .get(id)
                .and_then(|node| node.image.clone())
                .or_else(|| env.bg_image.take());
            if env.bg_image.is_none() && env.bg_mode != paida_stage3d::BackgroundMode::Color {
                return Err("背景图已移除，请重新选择背景".into());
            }
        }
        Ok(StageSnapshot {
            id: format!("snap-{}", uid()),
            created_at_ms: now_epoch_ms(),
            camera_id,
            frame_range,
            bound_refs,
            scene,
        })
    }

    fn write_stage_snapshot(&self, snapshot: &StageSnapshot) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(snapshot).map_err(|_| "无法序列化片场快照")?;
        if bytes.len() > MAX_STAGE_JSON_BYTES {
            return Err("片场快照数据超过大小上限".into());
        }
        let path = stage_snapshot_rel(&snapshot.scene.id, &snapshot.id);
        atomic_write_bytes(&self.root, &path, &bytes)
    }

    fn remember_stage_snapshot(&mut self, node_id: Id, snapshot: &StageSnapshot) {
        if let Some(node) = self.board.nodes.get_mut(&node_id)
            && let Some(stage) = node.stage.as_mut()
        {
            stage.latest_snapshot = Some(snapshot.id.clone());
        }
        self.changed();
    }

    pub fn stage_snapshot_restore(&mut self, node_id: Id, snapshot_id: &str) -> Result<StageRef> {
        self.require_writable_stage()?;
        if !is_safe_stage_id(snapshot_id) {
            return Err("无效的快照编号".into());
        }
        let stage_id = self
            .node(node_id)?
            .stage
            .as_ref()
            .ok_or("目标节点不是 3D 导演台")?
            .stage_id
            .clone();
        let snap = portable::read_snapshot(&self.root, &stage_id, snapshot_id)?;
        StageCopy::verify_scene(&self.root, &snap.scene)?;
        self.stage_save_scene(node_id, snap.scene)
    }

    pub fn stage_list_history(&self, node_id: Id) -> Result<Vec<StageHistoryEntry>> {
        let node = self.node(node_id)?;
        let stage = node.stage.as_ref().ok_or("目标节点不是 3D 导演台")?;
        load_stage_history_file(&self.root, &stage.stage_id)
    }

    pub fn stage_history_resend(&mut self, node_id: Id, entry_id: &str) -> Result<Id> {
        self.require_writable_stage()?;
        let history = self.stage_list_history(node_id)?;
        let entry = history
            .into_iter()
            .find(|e| e.id == entry_id)
            .ok_or("找不到对应的拍摄历史记录")?;
        let rel = entry.file;
        let full = check_safe_existing_file(&self.root, &rel)?.ok_or("拍摄成片文件已缺失")?;
        let stage_id = self.node(node_id)?.stage.as_ref().unwrap().stage_id.clone();
        match entry.kind {
            StageHistoryKind::Photo | StageHistoryKind::Depth => {
                let img = crate::imagery::load(&full)?;
                let size = crate::imagery::display_size(img.width(), img.height(), 300.);
                let pos = self.beside(node_id, size)?;
                let title = format!("3D 构图 · {}", entry.camera_name);
                self.transaction(|s| {
                    let id = s.board.add(Kind::Image, pos, &title);
                    let mut n = s.node(id)?.clone();
                    n.image = Some(rel.clone());
                    n.size = size;
                    n.prompt = entry.prompt.clone();
                    n.recipe = Some(crate::imagery::Recipe {
                        source: rel,
                        operation: crate::imagery::Operation::StageShot {
                            stage_node_id: node_id,
                            stage_id,
                            snapshot_id: entry.snapshot_id,
                            camera_id: entry.camera_id,
                        },
                    });
                    s.board.put(n);
                    s.board.connect(node_id, id);
                    s.record(Change::Remove(vec![id]));
                    s.selected = vec![id];
                    Ok(id)
                })
            }
            StageHistoryKind::Video => {
                let clip = crate::media::inspect_video(&self.root, rel, uid())?;
                let aspect = clip.width as f32 / clip.height as f32;
                let w = 426_f32.min(430. * aspect);
                let size = [w, w / aspect];
                let pos = self.beside(node_id, size)?;
                let title = format!("3D 预演 · {}", entry.camera_name);
                self.transaction(|s| {
                    let id = s.board.add(Kind::Video, pos, &title);
                    let mut n = s.node(id)?.clone();
                    n.size = size;
                    n.prompt = entry.prompt.clone();
                    n.roll.receive(clip);
                    s.board.put(n);
                    s.board.connect(node_id, id);
                    s.record(Change::Remove(vec![id]));
                    s.selected = vec![id];
                    Ok(id)
                })
            }
        }
    }
}
