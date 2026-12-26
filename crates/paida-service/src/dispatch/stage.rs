//! Dispatch handlers for 3D Director Stage operations.
use crate::operations::{
    StageApply, StageCapture, StageCreate, StageGet, StageImportModel, StageRenderVideo,
    StageSnapshotRestore,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    Session,
    canvas::Id,
    stage::{StageCaptureOptions, StageVideoOptions},
    stage3d,
};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, String>;

pub(super) fn catalog(s: &Session) -> Result<Value> {
    let mut val = stage3d::catalog_value();
    let models = s.stage_list_models()?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("models".into(), json!(models));
    }
    Ok(val)
}

pub(super) fn create(s: &mut Session, a: StageCreate) -> Result<Value> {
    if a.inputs.len() > 32 {
        return Err("单次最多连接 32 个输入".into());
    }
    let id = s.transaction(|s| {
        let id = match (a.source_node_id, a.template.as_deref()) {
            (Some(_), Some(_)) => return Err("请在已有片场和新建模板中选择一种".into()),
            (Some(source), None) => s.stage_fork(source, a.position, a.title.as_deref())?,
            (None, template) => s.stage_create(a.position, a.title.as_deref(), template)?,
        };
        for src in a.inputs {
            s.link(src, id, true)?;
        }
        Ok(id)
    })?;
    let scene = s.stage_load(id)?;
    Ok(json!({
        "node_id": id,
        "stage_id": scene.id,
        "active_camera": scene.active_camera_id,
        "camera_count": scene.cameras.len(),
    }))
}

pub(super) fn get(s: &Session, a: StageGet) -> Result<Value> {
    let scene = s.stage_load(a.node_id)?;
    let history = s.stage_list_history(a.node_id)?;
    let models = s.stage_list_models()?;
    let eval = stage3d::evaluate_frame(&scene, scene.timeline.start_frame);
    let shot = stage3d::describe_shot(&scene, &eval, scene.active_camera_id.as_deref(), None);
    let mut response = json!({
        "node_id": a.node_id,
        "scene": scene,
        "history": history,
        "models": models,
        "shot_summary": shot,
    });
    if let Some(ids) = a.guide_node_ids {
        response["guide_plan"] = json!(s.stage_guide_plan(a.node_id, &ids)?);
    }
    Ok(response)
}

pub(super) fn apply(s: &mut Session, a: StageApply) -> Result<Value> {
    let report = s.stage_apply(a.node_id, &a.ops, a.override_measured)?;
    let scene = s.stage_load(a.node_id)?;
    Ok(json!({
        "node_id": a.node_id,
        "report": report,
        "active_camera": scene.active_camera_id,
        "camera_count": scene.cameras.len(),
        "actor_count": scene.actors.len(),
        "prop_count": scene.props.len(),
    }))
}

pub(super) fn import_model(s: &mut Session, a: StageImportModel) -> Result<Value> {
    if a.data_base64.len() > 22_369_624 {
        return Err("通过接口导入的 3D 模型不能超过 16 MiB".into());
    }
    let bytes = STANDARD
        .decode(a.data_base64)
        .map_err(|_| "无效的 Base64 模型数据")?;
    let asset = s.stage_import_model_bytes(&a.name, &bytes)?;
    Ok(json!({ "model": asset }))
}

pub(super) fn snapshot_restore(s: &mut Session, a: StageSnapshotRestore) -> Result<Value> {
    let stage_ref = s.stage_snapshot_restore(a.node_id, &a.snapshot_id)?;
    Ok(json!({
        "node_id": a.node_id,
        "restored_snapshot": a.snapshot_id,
        "stage_id": stage_ref.stage_id,
        "active_camera": stage_ref.active_camera,
        "camera_count": stage_ref.camera_count,
    }))
}

pub(super) fn capture(s: &mut Session, a: StageCapture) -> Result<Value> {
    let res = s.stage_capture(
        a.node_id,
        StageCaptureOptions {
            camera_id: a.camera_id,
            all_cameras: a.all_cameras,
            frame: a.frame,
            width: a.width,
            height: a.height,
            include_depth: a.include_depth,
            show_labels: a.show_labels,
        },
    )?;
    Ok(json!(res))
}

pub(super) fn render_video(s: &mut Session, a: StageRenderVideo) -> Result<Id> {
    s.stage_render_video(
        a.node_id,
        StageVideoOptions {
            camera_id: a.camera_id,
            opening_node_id: a.opening_node_id,
            ambience_node_id: a.ambience_node_id,
            use_shot_cuts: a.use_shot_cuts,
            start_frame: a.start_frame,
            end_frame: a.end_frame,
            fps: a.fps,
            width: a.width,
            height: a.height,
            target_video_node: a.target_video_node,
        },
    )
}
