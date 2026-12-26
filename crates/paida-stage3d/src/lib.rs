//! Headless pure-Rust 3D Director Stage kernel shared by desktop GPU rendering,
//! software fallback, and standalone project service exports. Zero Rune deps.
pub mod glb;
pub mod math;
pub mod mesh;
mod mesh_props;
pub mod ops;
mod paths;
pub mod prompt_gen;
pub mod raster;
pub mod rig;
pub mod scene;
pub mod timeline;

pub use glb::{GlbError, LoadedGlb, MAX_GLB_BYTES, MAX_GLB_TRIANGLES, load_glb, load_glb_bytes};
pub use math::{Aabb, Mat4, Quat, Ray, Transform3D, Vec2, Vec3, Vec4};
pub use mesh::{
    MeshData, RenderInstance, RenderScene, Vertex, actor_clay_hex, build_render_scene,
    build_render_scene_lod,
};
pub use ops::{ApplyReport, StageOp, apply_ops, catalog_value, presets};
pub use prompt_gen::{ShotSummary, describe_shot, summarize_scene_for_director};
pub use raster::{
    CpuRasterScratch, Plan2dItem, Plan2dLayout, RenderFrameMeta, RenderOptions, RenderOutput,
    build_plan2d, render_depth, render_frame, render_frame_into, render_frame_with_assets,
};
pub use rig::{
    ActionPreset, BoneId, PosePreset, PoseState, SkeletonWorld, action_presets, bone_from_mixamo,
    compute_skeleton_world, pose_presets, solve_limb_ik,
};
pub use scene::{
    ActorEntity, ActorPreset, BackgroundMode, BoundRef, CalibrationLayer, CameraEntity,
    EnvironmentSpec, GeometrySource, LightSpec, MeasuredConstraint, OrbitCamera, PropEntity,
    PropShape, RoomBounds, StageAspect, StageGroup, StageHistoryEntry, StageHistoryKind,
    StageModelAsset, StageScene, StageSnapshot, TrajectoryPath,
};
pub use timeline::{
    ActionClip, AnimChannel, AnimTrack, EvaluatedActor, EvaluatedCamera, EvaluatedFrame,
    EvaluatedProp, Interpolation, Keyframe, MAX_TIMELINE_FRAMES, ShotCut, StageTimeline,
    evaluate_frame,
};
