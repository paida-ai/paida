//! Transactional application handlers for `StageOp`.
mod camera;
use super::{ApplyReport, StageOp, presets};
use crate::{
    math::{Transform3D, Vec3},
    rig::{END_PHONE_CALL, NOD, action_presets, preset_pose_state, solve_limb_ik},
    scene::{
        ActorEntity, BackgroundMode, CameraEntity, EnvironmentSpec, GeometrySource,
        MeasuredConstraint, PropEntity, RoomBounds, StageGroup, StageScene, TrajectoryPath,
    },
    timeline::{ActionClip, AnimTrack, Keyframe, ShotCut},
};
use camera::{apply_camera_preset, apply_env};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn next_id(prefix: &str, existing: impl Iterator<Item = String>) -> String {
    let used: BTreeSet<String> = existing.collect();
    for n in 1..=9999 {
        let candidate = format!("{prefix}-{n}");
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    format!("{prefix}-extra")
}

// Motion tracks and trajectories use entity IDs across all three object types.
fn next_camera_id(scene: &StageScene) -> String {
    next_id(
        "cam",
        scene
            .cameras
            .iter()
            .map(|c| c.id.clone())
            .chain(scene.actors.iter().map(|a| a.id.clone()))
            .chain(scene.props.iter().map(|p| p.id.clone())),
    )
}

/// A shot may override the static transform through a track or a path. Protect
/// both the existing target of a replaced path and its new target.
fn measured_motion_target<'a>(scene: &'a StageScene, op: &StageOp) -> Option<&'a str> {
    let measured = |id: &str| {
        scene
            .props
            .iter()
            .find(|p| p.source == GeometrySource::Measured && p.id == id)
            .map(|p| p.id.as_str())
    };
    let prior_path_target = |id: &str| {
        scene
            .trajectories
            .iter()
            .filter(|path| path.id == id)
            .filter_map(|path| path.target_entity.as_deref())
            .find_map(measured)
    };
    match op {
        StageOp::SetKeyframe { entity_id, .. } | StageOp::RemoveKeyframe { entity_id, .. } => {
            measured(entity_id)
        }
        StageOp::AddTrajectory {
            id, target_entity, ..
        } => id
            .as_deref()
            .and_then(prior_path_target)
            .or_else(|| target_entity.as_deref().and_then(measured)),
        StageOp::RemoveTrajectory { id } => prior_path_target(id),
        // Removing an actor clears its tracks. A preset can add a camera path.
        // A legacy scene might have reused a prop ID for either entity.
        StageOp::RemoveActor { id }
        | StageOp::ApplyCameraPreset {
            camera_id: Some(id),
            ..
        } => measured(id),
        _ => None,
    }
}

pub(super) fn apply_one(
    s: &mut StageScene,
    op: &StageOp,
    override_measured: bool,
    report: &mut ApplyReport,
) -> Result<(), String> {
    if !override_measured && let Some(id) = measured_motion_target(s, op) {
        report.skipped_measured.push(id.to_owned());
        return Ok(());
    }
    match op.clone() {
        StageOp::AddActor {
            id,
            name,
            preset,
            position,
            rotation_deg,
            color_index,
            character_node,
            outfit_label,
            pose_preset,
        } => {
            let aid = id.unwrap_or_else(|| next_id("actor", s.actors.iter().map(|a| a.id.clone())));
            if s.actors.iter().any(|a| a.id == aid) {
                return Err(format!("角色标识 {aid} 已存在"));
            }
            let pose = pose_preset
                .as_deref()
                .map(preset_pose_state)
                .unwrap_or_default();
            s.actors.push(ActorEntity {
                id: aid.clone(),
                name,
                preset,
                model_asset: None,
                character_node,
                outfit_label,
                color_index: color_index.unwrap_or(s.actors.len() as u8),
                opacity: 1.0,
                auto_orient_path: true,
                transform: Transform3D {
                    position,
                    rotation_deg,
                    scale: [1.0; 3],
                },
                pose,
                visible: true,
                locked: false,
                group_id: None,
            });
            report.created_ids.push(aid);
        }
        StageOp::UpdateActor {
            id,
            name,
            position,
            rotation_deg,
            scale,
            color_index,
            character_node,
            outfit_label,
            model_asset,
            visible,
            locked,
        } => {
            let actor = s
                .actors
                .iter_mut()
                .find(|a| a.id == id)
                .ok_or_else(|| format!("找不到角色 {id}"))?;
            if let Some(v) = locked {
                actor.locked = v;
            }
            if actor.locked && locked.is_none() {
                return Err(format!("角色 {} 已锁定", actor.name));
            }
            if let Some(v) = name {
                actor.name = v;
            }
            if let Some(v) = position {
                actor.transform.position = v;
            }
            if let Some(v) = rotation_deg {
                actor.transform.rotation_deg = v;
            }
            if let Some(v) = scale {
                actor.transform.scale = v;
            }
            if let Some(v) = color_index {
                actor.color_index = v;
            }
            if let Some(v) = character_node {
                actor.character_node = Some(v);
            }
            if let Some(v) = outfit_label {
                actor.outfit_label = Some(v);
            }
            if let Some(v) = model_asset {
                actor.model_asset = Some(v);
            }
            if let Some(v) = visible {
                actor.visible = v;
            }
        }
        StageOp::RemoveActor { id } => {
            s.actors.retain(|a| a.id != id);
            s.timeline.tracks.retain(|t| t.entity_id != id);
            s.timeline.action_clips.retain(|c| c.actor_id != id);
        }
        StageOp::SetPose {
            actor_id,
            preset_id,
        } => {
            let actor = s
                .actors
                .iter_mut()
                .find(|a| a.id == actor_id)
                .ok_or_else(|| format!("找不到角色 {actor_id}"))?;
            actor.pose = preset_pose_state(&preset_id);
        }
        StageOp::SetBoneRotation {
            actor_id,
            bone,
            euler_deg,
        } => {
            let actor = s
                .actors
                .iter_mut()
                .find(|a| a.id == actor_id)
                .ok_or_else(|| format!("找不到角色 {actor_id}"))?;
            actor.pose.bone_euler_deg.insert(bone, euler_deg);
        }
        StageOp::SolveJointIk {
            actor_id,
            bone,
            target_world,
        } => {
            let actor = s
                .actors
                .iter_mut()
                .find(|a| a.id == actor_id)
                .ok_or_else(|| format!("找不到角色 {actor_id}"))?;
            solve_limb_ik(
                actor.transform,
                actor.preset.height_m(),
                &mut actor.pose,
                bone,
                Vec3::from_array(target_world),
            );
        }
        StageOp::AddProp {
            id,
            name,
            shape,
            dimensions,
            position,
            rotation_deg,
            source,
            model_asset,
            material_node,
            material_label,
        } => {
            let pid = id.unwrap_or_else(|| next_id("prop", s.props.iter().map(|p| p.id.clone())));
            if s.props.iter().any(|p| p.id == pid) {
                return Err(format!("道具标识 {pid} 已存在"));
            }
            s.props.push(PropEntity {
                id: pid.clone(),
                name,
                shape,
                dimensions: dimensions.unwrap_or_else(|| shape.default_dimensions()),
                model_asset,
                material_node,
                material_label,
                color_index: s.props.len() as u8,
                opacity: 1.0,
                source,
                transform: Transform3D {
                    position,
                    rotation_deg,
                    scale: [1.0; 3],
                },
                visible: true,
                locked: false,
                group_id: None,
            });
            report.created_ids.push(pid);
        }
        StageOp::UpdateProp {
            id,
            name,
            position,
            rotation_deg,
            scale,
            dimensions,
            source,
            material_node,
            material_label,
            color_index,
            visible,
            locked,
        } => {
            let prop = s
                .props
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| format!("找不到道具 {id}"))?;
            // Only the caller can authorize a remeasurement. A source label
            // cannot grant permission, or downgrade the lock for the next op.
            let changes_measurement = position.is_some()
                || rotation_deg.is_some()
                || scale.is_some()
                || dimensions.is_some()
                || source.is_some_and(|value| value != prop.source);
            if prop.source == GeometrySource::Measured && changes_measurement && !override_measured
            {
                report.skipped_measured.push(prop.id.clone());
                if material_node.is_none() && material_label.is_none() && color_index.is_none() {
                    return Ok(());
                }
                if let Some(v) = material_node {
                    prop.material_node = Some(v);
                }
                if let Some(v) = material_label {
                    prop.material_label = Some(v);
                }
                if let Some(v) = color_index {
                    prop.color_index = v;
                }
                report.applied += 1;
                return Ok(());
            }
            if let Some(v) = locked {
                prop.locked = v;
            }
            if prop.locked && locked.is_none() {
                return Err(format!("道具 {} 已锁定", prop.name));
            }
            if let Some(v) = name {
                prop.name = v;
            }
            if let Some(v) = position {
                prop.transform.position = v;
            }
            if let Some(v) = rotation_deg {
                prop.transform.rotation_deg = v;
            }
            if let Some(v) = scale {
                prop.transform.scale = v;
            }
            if let Some(v) = dimensions {
                prop.dimensions = v;
            }
            if let Some(v) = source {
                prop.source = v;
            }
            if let Some(v) = material_node {
                prop.material_node = Some(v);
            }
            if let Some(v) = material_label {
                prop.material_label = Some(v);
            }
            if let Some(v) = color_index {
                prop.color_index = v;
            }
            if let Some(v) = visible {
                prop.visible = v;
            }
        }
        StageOp::RemoveProp { id } => {
            if let Some(p) = s.props.iter().find(|p| p.id == id)
                && p.source == GeometrySource::Measured
                && !override_measured
            {
                report.skipped_measured.push(id);
                return Ok(());
            }
            s.props.retain(|p| p.id != id);
            s.timeline.tracks.retain(|t| t.entity_id != id);
        }
        StageOp::AddCamera {
            id,
            name,
            position,
            target,
            look_at_actor,
            fov_deg,
            aspect,
            preset_id,
        } => {
            let cid = id.unwrap_or_else(|| next_camera_id(s));
            if s.cameras.iter().any(|c| c.id == cid) {
                return Err(format!("机位标识 {cid} 已存在"));
            }
            s.cameras.push(CameraEntity {
                id: cid.clone(),
                name,
                position,
                target,
                look_at_actor,
                fov_deg: fov_deg.unwrap_or(46.0),
                aspect: aspect.unwrap_or_default(),
                preset_id,
                roll_deg: 0.0,
                visible: true,
                locked: false,
                group_id: None,
            });
            if s.active_camera_id.is_none() {
                s.active_camera_id = Some(cid.clone());
            }
            report.created_ids.push(cid);
        }
        StageOp::UpdateCamera {
            id,
            name,
            position,
            target,
            look_at_actor,
            fov_deg,
            roll_deg,
            aspect,
            visible,
            locked,
        } => {
            let cam = s
                .cameras
                .iter_mut()
                .find(|c| c.id == id)
                .ok_or_else(|| format!("找不到机位 {id}"))?;
            if let Some(v) = locked {
                cam.locked = v;
            }
            if let Some(v) = name {
                cam.name = v;
            }
            if let Some(v) = position {
                cam.position = v;
            }
            if let Some(v) = target {
                cam.target = v;
            }
            if let Some(v) = look_at_actor {
                cam.look_at_actor = v;
            }
            if let Some(v) = fov_deg {
                cam.fov_deg = v;
            }
            if let Some(v) = roll_deg {
                cam.roll_deg = v;
            }
            if let Some(v) = aspect {
                cam.aspect = v;
            }
            if let Some(v) = visible {
                cam.visible = v;
            }
        }
        StageOp::RemoveCamera { id } => {
            if s.cameras.len() <= 1 {
                return Err("至少需要保留一个机位".into());
            }
            s.cameras.retain(|c| c.id != id);
            s.timeline.shot_cuts.retain(|c| c.camera_id != id);
            if s.active_camera_id.as_deref() == Some(id.as_str()) {
                s.active_camera_id = s.cameras.first().map(|c| c.id.clone());
            }
        }
        StageOp::SetActiveCamera { id } => {
            if !s.cameras.iter().any(|c| c.id == id) {
                return Err(format!("找不到机位 {id}"));
            }
            s.active_camera_id = Some(id);
        }
        StageOp::ApplyCameraPreset {
            camera_id,
            preset_id,
            focus_actor,
        } => apply_camera_preset(s, camera_id, &preset_id, focus_actor, report)?,
        StageOp::AddTrajectory {
            id,
            name,
            points,
            closed,
            target_entity,
            start_frame,
            end_frame,
            auto_orient,
            walk_cycle,
        } => {
            if points.len() < 2 {
                return Err("轨迹至少需要 2 个控制点".into());
            }
            let tid =
                id.unwrap_or_else(|| next_id("path", s.trajectories.iter().map(|t| t.id.clone())));
            s.trajectories.retain(|t| t.id != tid);
            s.trajectories.push(TrajectoryPath {
                id: tid.clone(),
                name,
                points,
                closed,
                target_entity,
                start_frame: start_frame.unwrap_or(s.timeline.start_frame),
                end_frame: end_frame.unwrap_or(s.timeline.end_frame),
                auto_orient: auto_orient.unwrap_or(true),
                walk_cycle: walk_cycle.unwrap_or(true),
            });
            report.created_ids.push(tid);
        }
        StageOp::RemoveTrajectory { id } => s.trajectories.retain(|t| t.id != id),
        StageOp::SetKeyframe {
            entity_id,
            channel,
            frame,
            value,
            interp,
        } => {
            let track = if let Some(t) = s
                .timeline
                .tracks
                .iter_mut()
                .find(|t| t.entity_id == entity_id && t.channel == channel)
            {
                t
            } else {
                s.timeline.tracks.push(AnimTrack {
                    entity_id,
                    channel,
                    keyframes: Vec::new(),
                });
                s.timeline.tracks.last_mut().unwrap()
            };
            track.keyframes.retain(|k| k.frame != frame);
            track.keyframes.push(Keyframe {
                frame,
                value,
                interp,
            });
            track.keyframes.sort_by_key(|k| k.frame);
        }
        StageOp::RemoveKeyframe {
            entity_id,
            channel,
            frame,
        } => {
            if let Some(t) = s
                .timeline
                .tracks
                .iter_mut()
                .find(|t| t.entity_id == entity_id && t.channel == channel)
            {
                t.keyframes.retain(|k| k.frame != frame);
            }
            s.timeline.tracks.retain(|t| !t.keyframes.is_empty());
        }
        StageOp::AddActionClip {
            id,
            actor_id,
            action_id,
            start_frame,
            end_frame,
            speed,
            loops,
        } => {
            let actor = s
                .actors
                .iter()
                .find(|a| a.id == actor_id)
                .ok_or_else(|| format!("找不到角色 {actor_id}"))?;
            let action = action_presets()
                .iter()
                .find(|a| a.id == action_id)
                .ok_or_else(|| format!("动作库中找不到动作 {action_id}"))?;
            let gesture = matches!(action.id, END_PHONE_CALL | NOD);
            if gesture && actor.model_asset.is_some() {
                return Err(format!(
                    "{}需要内置人偶骨骼，静态 GLB 模型无法执行",
                    action.name
                ));
            }
            let cid = id.unwrap_or_else(|| {
                next_id("clip", s.timeline.action_clips.iter().map(|c| c.id.clone()))
            });
            // Keep the historical implicit looping default for existing actions.
            let loops = loops.unwrap_or(if gesture { action.loops } else { true });
            s.timeline.action_clips.retain(|c| c.id != cid);
            s.timeline.action_clips.push(ActionClip {
                id: cid.clone(),
                actor_id,
                action_id,
                start_frame,
                end_frame,
                speed: speed.unwrap_or(1.0),
                loops,
            });
            report.created_ids.push(cid);
        }
        StageOp::RemoveActionClip { id } => s.timeline.action_clips.retain(|c| c.id != id),
        StageOp::SetShotCut {
            start_frame,
            end_frame,
            camera_id,
        } => {
            if !s.cameras.iter().any(|c| c.id == camera_id) {
                return Err(format!("分镜机位 {camera_id} 不存在"));
            }
            s.timeline
                .shot_cuts
                .retain(|c| c.end_frame < start_frame || c.start_frame > end_frame);
            s.timeline.shot_cuts.push(ShotCut {
                start_frame,
                end_frame,
                camera_id,
            });
            s.timeline.shot_cuts.sort_by_key(|c| c.start_frame);
        }
        StageOp::ClearShotCuts => s.timeline.shot_cuts.clear(),
        StageOp::SetTimelineRange {
            fps,
            start_frame,
            end_frame,
        } => {
            if let Some(v) = fps {
                s.timeline.fps = v;
            }
            if let Some(v) = start_frame {
                s.timeline.start_frame = v;
            }
            if let Some(v) = end_frame {
                s.timeline.end_frame = v;
            }
        }
        StageOp::SetEnvironment {
            bg_mode,
            bg_color,
            bg_source_node,
            bg_image,
            ground_visible,
            ground_snap,
            ground_opacity,
            ground_height,
            show_labels,
            show_skeleton,
            key_light_intensity,
            key_light_yaw_deg,
            key_light_pitch_deg,
            fill_light_intensity,
        } => apply_env(
            &mut s.environment,
            bg_mode,
            bg_color,
            bg_source_node,
            bg_image,
            ground_visible,
            ground_snap,
            ground_opacity,
            ground_height,
            show_labels,
            show_skeleton,
            key_light_intensity,
            key_light_yaw_deg,
            key_light_pitch_deg,
            fill_light_intensity,
        ),
        StageOp::SetCalibrationRoom {
            width_m,
            depth_m,
            height_m,
            source,
        } => {
            if s.calibration
                .room
                .as_ref()
                .is_some_and(|r| r.source == GeometrySource::Measured)
                && !override_measured
            {
                report.skipped_measured.push("calibration.room".into());
                return Ok(());
            }
            if !(1.0..=100.0).contains(&width_m)
                || !(1.0..=100.0).contains(&depth_m)
                || !(1.5..=30.0).contains(&height_m)
            {
                return Err("房间实测尺寸超出合理范围".into());
            }
            s.calibration.room = Some(RoomBounds {
                width_m,
                depth_m,
                height_m,
                source,
            });
        }
        StageOp::SetMeasurement {
            id,
            label,
            from,
            to,
            distance_m,
            source,
        } => {
            let mid = id.unwrap_or_else(|| {
                next_id(
                    "measure",
                    s.calibration.measurements.iter().map(|m| m.id.clone()),
                )
            });
            if s.calibration
                .measurements
                .iter()
                .any(|m| m.id == mid && m.source == GeometrySource::Measured)
                && !override_measured
            {
                report.skipped_measured.push(mid);
                return Ok(());
            }
            s.calibration.measurements.retain(|m| m.id != mid);
            s.calibration.measurements.push(MeasuredConstraint {
                id: mid.clone(),
                label,
                from,
                to,
                distance_m: distance_m.max(0.05),
                source,
            });
            report.created_ids.push(mid);
        }
        StageOp::RemoveMeasurement { id } => {
            if s.calibration
                .measurements
                .iter()
                .any(|m| m.id == id && m.source == GeometrySource::Measured)
                && !override_measured
            {
                report.skipped_measured.push(id);
                return Ok(());
            }
            s.calibration.measurements.retain(|m| m.id != id);
        }
        StageOp::SetGroup {
            id,
            name,
            visible,
            locked,
        } => {
            s.groups.retain(|g| g.id != id);
            s.groups.push(StageGroup {
                id,
                name,
                visible,
                locked,
            });
        }
        StageOp::SetEntityAppearance {
            id,
            opacity,
            auto_orient_path,
        } => {
            if let Some(a) = s.actors.iter_mut().find(|a| a.id == id) {
                if let Some(v) = opacity {
                    a.opacity = v.clamp(0.1, 1.0);
                }
                if let Some(v) = auto_orient_path {
                    a.auto_orient_path = v;
                }
            } else if let Some(p) = s.props.iter_mut().find(|p| p.id == id) {
                if let Some(v) = opacity {
                    p.opacity = v.clamp(0.1, 1.0);
                }
            } else {
                return Err(format!("找不到对象 {id}"));
            }
        }
        StageOp::SetStudioLighting {
            ground_color,
            exposure,
            shadows_enabled,
            key_light_color,
            fill_light_color,
            rim_light_intensity,
            rim_light_color,
        } => {
            let env = &mut s.environment;
            if let Some(v) = ground_color {
                env.ground_color = v;
            }
            if let Some(v) = exposure {
                env.exposure = v.clamp(0.4, 2.5);
            }
            if let Some(v) = shadows_enabled {
                env.shadows_enabled = v;
            }
            if let Some(v) = key_light_color {
                env.key_light.color = v;
            }
            if let Some(v) = fill_light_color {
                env.fill_light.color = v;
            }
            if let Some(v) = rim_light_intensity {
                env.rim_light.intensity = v.clamp(0.0, 5.0);
            }
            if let Some(v) = rim_light_color {
                env.rim_light.color = v;
            }
        }
    }
    report.applied += 1;
    Ok(())
}
