//! Structured 3D stage operations (shared by UI, MCP/HTTP, and Director Agent)
//! with `GeometrySource::Measured` calibration protection.
mod apply;
pub mod presets;

pub use presets::{CameraPreset, catalog_value};

use crate::{
    rig::BoneId,
    scene::{ActorPreset, BackgroundMode, GeometrySource, PropShape, StageAspect, StageScene},
    timeline::{AnimChannel, Interpolation},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MAX_OPS_PER_BATCH: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum StageOp {
    AddActor {
        id: Option<String>,
        name: String,
        #[serde(default)]
        preset: ActorPreset,
        position: [f32; 3],
        #[serde(default)]
        rotation_deg: [f32; 3],
        #[serde(default)]
        color_index: Option<u8>,
        #[serde(default)]
        character_node: Option<u64>,
        #[serde(default)]
        outfit_label: Option<String>,
        #[serde(default)]
        pose_preset: Option<String>,
    },
    UpdateActor {
        id: String,
        name: Option<String>,
        position: Option<[f32; 3]>,
        rotation_deg: Option<[f32; 3]>,
        scale: Option<[f32; 3]>,
        color_index: Option<u8>,
        character_node: Option<u64>,
        outfit_label: Option<String>,
        model_asset: Option<PathBuf>,
        visible: Option<bool>,
        locked: Option<bool>,
    },
    RemoveActor {
        id: String,
    },
    SetPose {
        actor_id: String,
        preset_id: String,
    },
    SetBoneRotation {
        actor_id: String,
        bone: BoneId,
        euler_deg: [f32; 3],
    },
    SolveJointIk {
        actor_id: String,
        bone: BoneId,
        target_world: [f32; 3],
    },
    AddProp {
        id: Option<String>,
        name: String,
        shape: PropShape,
        dimensions: Option<[f32; 3]>,
        position: [f32; 3],
        #[serde(default)]
        rotation_deg: [f32; 3],
        #[serde(default)]
        source: GeometrySource,
        #[serde(default)]
        model_asset: Option<PathBuf>,
        #[serde(default)]
        material_node: Option<u64>,
        #[serde(default)]
        material_label: Option<String>,
    },
    UpdateProp {
        id: String,
        name: Option<String>,
        position: Option<[f32; 3]>,
        rotation_deg: Option<[f32; 3]>,
        scale: Option<[f32; 3]>,
        dimensions: Option<[f32; 3]>,
        source: Option<GeometrySource>,
        material_node: Option<u64>,
        material_label: Option<String>,
        color_index: Option<u8>,
        visible: Option<bool>,
        locked: Option<bool>,
    },
    RemoveProp {
        id: String,
    },
    AddCamera {
        id: Option<String>,
        name: String,
        position: [f32; 3],
        target: [f32; 3],
        #[serde(default)]
        look_at_actor: Option<String>,
        fov_deg: Option<f32>,
        aspect: Option<StageAspect>,
        preset_id: Option<String>,
    },
    UpdateCamera {
        id: String,
        name: Option<String>,
        position: Option<[f32; 3]>,
        target: Option<[f32; 3]>,
        look_at_actor: Option<Option<String>>,
        fov_deg: Option<f32>,
        roll_deg: Option<f32>,
        aspect: Option<StageAspect>,
        visible: Option<bool>,
        locked: Option<bool>,
    },
    RemoveCamera {
        id: String,
    },
    SetActiveCamera {
        id: String,
    },
    ApplyCameraPreset {
        camera_id: Option<String>,
        preset_id: String,
        focus_actor: Option<String>,
    },
    AddTrajectory {
        id: Option<String>,
        name: String,
        points: Vec<[f32; 3]>,
        #[serde(default)]
        closed: bool,
        target_entity: Option<String>,
        start_frame: Option<u32>,
        end_frame: Option<u32>,
        auto_orient: Option<bool>,
        walk_cycle: Option<bool>,
    },
    RemoveTrajectory {
        id: String,
    },
    SetKeyframe {
        entity_id: String,
        channel: AnimChannel,
        frame: u32,
        value: [f32; 3],
        #[serde(default)]
        interp: Interpolation,
    },
    RemoveKeyframe {
        entity_id: String,
        channel: AnimChannel,
        frame: u32,
    },
    AddActionClip {
        id: Option<String>,
        actor_id: String,
        action_id: String,
        start_frame: u32,
        end_frame: u32,
        speed: Option<f32>,
        loops: Option<bool>,
    },
    RemoveActionClip {
        id: String,
    },
    SetShotCut {
        start_frame: u32,
        end_frame: u32,
        camera_id: String,
    },
    ClearShotCuts,
    SetTimelineRange {
        fps: Option<u32>,
        start_frame: Option<u32>,
        end_frame: Option<u32>,
    },
    SetEnvironment {
        bg_mode: Option<BackgroundMode>,
        bg_color: Option<[u8; 3]>,
        bg_source_node: Option<Option<u64>>,
        bg_image: Option<Option<PathBuf>>,
        ground_visible: Option<bool>,
        ground_snap: Option<bool>,
        ground_opacity: Option<f32>,
        ground_height: Option<f32>,
        show_labels: Option<bool>,
        show_skeleton: Option<bool>,
        key_light_intensity: Option<f32>,
        key_light_yaw_deg: Option<f32>,
        key_light_pitch_deg: Option<f32>,
        fill_light_intensity: Option<f32>,
    },
    SetCalibrationRoom {
        width_m: f32,
        depth_m: f32,
        height_m: f32,
        #[serde(default)]
        source: GeometrySource,
    },
    SetMeasurement {
        id: Option<String>,
        label: String,
        from: [f32; 3],
        to: [f32; 3],
        distance_m: f32,
        #[serde(default)]
        source: GeometrySource,
    },
    RemoveMeasurement {
        id: String,
    },
    SetGroup {
        id: String,
        name: String,
        visible: bool,
        locked: bool,
    },
    SetEntityAppearance {
        id: String,
        opacity: Option<f32>,
        auto_orient_path: Option<bool>,
    },
    SetStudioLighting {
        ground_color: Option<[u8; 3]>,
        exposure: Option<f32>,
        shadows_enabled: Option<bool>,
        key_light_color: Option<[u8; 3]>,
        fill_light_color: Option<[u8; 3]>,
        rim_light_intensity: Option<f32>,
        rim_light_color: Option<[u8; 3]>,
    },
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ApplyReport {
    pub applied: usize,
    pub skipped_measured: Vec<String>,
    pub created_ids: Vec<String>,
}

pub fn apply_ops(
    scene: &mut StageScene,
    ops: &[StageOp],
    override_measured: bool,
) -> Result<ApplyReport, String> {
    if ops.len() > MAX_OPS_PER_BATCH {
        return Err(format!("单次最多提交 {MAX_OPS_PER_BATCH} 条片场操作"));
    }
    let mut working = scene.clone();
    let mut report = ApplyReport::default();
    for op in ops {
        apply::apply_one(&mut working, op, override_measured, &mut report)?;
    }
    working.validate()?;
    *scene = working;
    Ok(report)
}
