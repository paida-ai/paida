//! A local continuity check. Compare the scene being encoded, including the
//! effective first cut and resolved assets. Never substitute a still for frame 0.
use super::{Session, StageVideoOptions, capture_dims, shot_cut_camera};
use crate::{
    canvas::{Id, Kind},
    imagery::{self, Operation},
    project::MEDIA,
    session::Result,
    stage::{check_safe_existing_file, read_bounded},
};
use image::RgbaImage;
use paida_stage3d::{
    BoundRef, LoadedGlb, RenderOptions, StageHistoryEntry, StageHistoryKind, StageScene,
    render_frame_with_assets,
};
use std::{collections::HashMap, path::PathBuf};

pub(super) fn video_frame_options(
    scene: &StageScene,
    camera: Option<&str>,
    cuts: bool,
    frame: u32,
    [width, height]: [u32; 2],
) -> RenderOptions {
    let active = if cuts {
        shot_cut_camera(scene, frame).or(camera)
    } else {
        camera
    };
    RenderOptions {
        width,
        height,
        frame,
        camera_id: active.map(str::to_owned),
        use_director_view: active.is_none(),
        selected_id: None,
        show_grid: false,
        show_overlays: false,
        show_cameras: false,
        low_lod: false,
    }
}

impl Session {
    pub(super) fn color_capture(
        &self,
        owner: Id,
        scene_id: &str,
        id: Id,
        history: &[StageHistoryEntry],
    ) -> Result<(RgbaImage, String, String)> {
        let invalid = "请选本片场拍摄且未修改的彩色机位照片";
        let node = self.node(id)?;
        let recipe = node.recipe.as_ref().ok_or(invalid)?;
        let Operation::StageShot {
            stage_node_id,
            stage_id,
            snapshot_id,
            camera_id,
        } = &recipe.operation
        else {
            return Err(invalid.into());
        };
        let file = &recipe.source;
        if node.kind != Kind::Image
            || *stage_node_id != owner
            || scene_id != *stage_id
            || node.image.as_ref() != Some(file)
            || !file.starts_with(MEDIA)
            || !history.iter().any(|e| {
                e.kind == StageHistoryKind::Photo
                    && e.snapshot_id == *snapshot_id
                    && e.camera_id == *camera_id
                    && e.file == *file
            })
        {
            return Err(invalid.into());
        }
        let path = check_safe_existing_file(&self.root, file)?.ok_or("起幅照片已丢失")?;
        let bytes = read_bounded(&path, 24 * 1024 * 1024)?;
        // Reject oversized or malformed frames before decoding their pixels.
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() < 24 {
            return Err("起幅照片不是有效的 PNG".into());
        }
        let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        let size = [w, h];
        if !size.iter().all(|v| (128..=2048).contains(v) && v % 2 == 0) {
            return Err("起幅照片尺寸无效，请重新拍摄".into());
        }
        let photo = imagery::load_bytes(&bytes)?;
        if [photo.width(), photo.height()] != size {
            return Err(invalid.into());
        }
        Ok((photo, snapshot_id.clone(), camera_id.clone()))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_stage_opening(
        &self,
        owner: Id,
        scene: &StageScene,
        options: &StageVideoOptions,
        camera: Option<&str>,
        start: u32,
        models: &HashMap<PathBuf, LoadedGlb>,
        background: Option<&RgbaImage>,
    ) -> Result<([u32; 2], Option<BoundRef>)> {
        let Some(id) = options.opening_node_id else {
            return Ok((
                capture_dims(scene, camera, options.width, options.height),
                None,
            ));
        };
        let (reference, snapshot_id, _) =
            self.color_capture(owner, &scene.id, id, &self.stage_list_history(owner)?)?;
        let size = [reference.width(), reference.height()];
        let [w, h] = size;
        if !matches!((options.width, options.height), (None, None))
            && (options.width, options.height) != (Some(w), Some(h))
        {
            return Err(format!("起幅照片为 {w} × {h}，请使用相同尺寸或省略宽高"));
        }
        let view = video_frame_options(scene, camera, options.use_shot_cuts, start, size);
        let first = render_frame_with_assets(scene, &view, models, background);
        if first.rgba != reference {
            return Err(format!(
                "起幅与照片节点 {id} 不一致，请核对第 {start} 帧的机位、人物姿势、场景和分镜"
            ));
        }
        let binding = BoundRef {
            node_id: id,
            role: "opening".into(),
            entity_id: snapshot_id,
            label: "起幅照片".into(),
        };
        Ok((size, Some(binding)))
    }
}
