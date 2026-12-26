//! Frame-accurate keyframe evaluator, action clip blender, trajectory follower,
//! and storyboard camera-cut switcher (default 30 fps, 0..150 up to 900 frames).
use crate::{
    math::{Mat4, Transform3D, Vec3, sample_spline, smooth_bezier},
    rig::{
        BoneId, END_PHONE_CALL, NOD, PoseState, SkeletonWorld, compute_skeleton_world,
        end_phone_call, nod, sample_action_pose,
    },
    scene::{ActorEntity, CameraEntity, PropEntity, StageAspect, StageScene},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_FPS: u32 = 30;
pub const DEFAULT_END_FRAME: u32 = 150;
pub const MAX_TIMELINE_FRAMES: u32 = 900;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    #[default]
    Linear,
    Bezier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnimChannel {
    Position,
    Rotation,
    Scale,
    CameraTarget,
    CameraFov,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Keyframe {
    pub frame: u32,
    pub value: [f32; 3],
    #[serde(default)]
    pub interp: Interpolation,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AnimTrack {
    pub entity_id: String,
    pub channel: AnimChannel,
    pub keyframes: Vec<Keyframe>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ActionClip {
    pub id: String,
    pub actor_id: String,
    pub action_id: String,
    pub start_frame: u32,
    pub end_frame: u32,
    pub speed: f32,
    pub loops: bool,
}

impl Default for ActionClip {
    fn default() -> Self {
        Self {
            id: "clip-1".into(),
            actor_id: "actor-1".into(),
            action_id: "walk_cycle".into(),
            start_frame: 0,
            end_frame: 90,
            speed: 1.0,
            loops: true,
        }
    }
}

impl ActionClip {
    fn phase(&self, frame: u32) -> f32 {
        let elapsed = frame.saturating_sub(self.start_frame) as f32 * self.speed;
        let span = self.end_frame.saturating_sub(self.start_frame).max(1) as f32;
        let cycle_frames = match self.action_id.as_str() {
            "walk_cycle" => 36.0,
            "run_cycle" => 24.0,
            "wave_hand" => 48.0,
            _ => span,
        };
        if self.loops {
            (elapsed / cycle_frames).rem_euclid(1.0)
        } else {
            (elapsed / span).clamp(0.0, 1.0)
        }
    }

    // Gestures always resolve at the clip boundary. Below 1×, ease into the
    // movement more slowly. Above 1×, hold the rest pose after a complete cycle.
    fn gesture_phase(&self, frame: u32) -> (f32, bool) {
        if frame >= self.end_frame {
            return (1.0, false);
        }
        let span = self.end_frame.saturating_sub(self.start_frame).max(1) as f32;
        let u = (frame.saturating_sub(self.start_frame) as f32 / span).clamp(0.0, 1.0);
        if self.speed < 1.0 {
            return (u * (self.speed + (1.0 - self.speed) * u), false);
        }
        let elapsed = u * self.speed;
        let cycles = if self.loops { self.speed.floor() } else { 1.0 };
        if elapsed >= cycles {
            (1.0, false)
        } else {
            (elapsed.fract(), elapsed >= 1.0)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShotCut {
    pub start_frame: u32,
    pub end_frame: u32,
    pub camera_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct StageTimeline {
    pub fps: u32,
    pub start_frame: u32,
    pub end_frame: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<AnimTrack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action_clips: Vec<ActionClip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shot_cuts: Vec<ShotCut>,
}

impl Default for StageTimeline {
    fn default() -> Self {
        Self {
            fps: DEFAULT_FPS,
            start_frame: 0,
            end_frame: DEFAULT_END_FRAME,
            tracks: Vec::new(),
            action_clips: Vec::new(),
            shot_cuts: Vec::new(),
        }
    }
}

impl StageTimeline {
    pub fn validate(&self) -> Result<(), String> {
        if !(12..=60).contains(&self.fps) {
            return Err("时间轴帧率需在 12 到 60 fps 之间".into());
        }
        if self.end_frame < self.start_frame || self.end_frame > MAX_TIMELINE_FRAMES {
            return Err(format!(
                "时间轴帧范围需在 0 到 {MAX_TIMELINE_FRAMES} 帧之间"
            ));
        }
        for clip in &self.action_clips {
            if !(0.1..=4.0).contains(&clip.speed) || clip.end_frame <= clip.start_frame {
                return Err(format!("动作片段 {} 参数无效", clip.id));
            }
        }
        Ok(())
    }

    pub fn sample(&self, entity_id: &str, channel: AnimChannel, frame: f32) -> Option<[f32; 3]> {
        let track = self
            .tracks
            .iter()
            .find(|t| t.entity_id == entity_id && t.channel == channel)?;
        sample_keyframes(&track.keyframes, frame)
    }

    pub fn active_cut_camera(&self, frame: u32) -> Option<&str> {
        self.shot_cuts
            .iter()
            .find(|c| frame >= c.start_frame && frame <= c.end_frame)
            .map(|c| c.camera_id.as_str())
    }

    /// Resolve the call and release from the timeline, not the previously
    /// displayed frame. Removing a release thus restores the original call.
    fn apply_actor_actions(&self, actor: &str, frame: u32, pose: &mut PoseState) {
        let begun = self
            .action_clips
            .iter()
            .filter(|c| c.actor_id == actor && c.start_frame <= frame);
        let release = begun
            .clone()
            .filter(|c| c.action_id == END_PHONE_CALL)
            .max_by_key(|c| c.start_frame);
        let mut response = None;
        for clip in begun.clone().filter(|c| frame <= c.end_frame) {
            match clip.action_id.as_str() {
                END_PHONE_CALL => continue,
                "phone_call" if release.is_some_and(|r| r.start_frame >= clip.start_frame) => {
                    continue;
                }
                NOD => response = Some(clip),
                _ => {
                    let overlay = sample_action_pose(&clip.action_id, clip.phase(frame));
                    *pose = blend_pose(pose, &overlay);
                }
            }
        }
        if let Some(r) = release.filter(|r| frame <= r.end_frame) {
            // Only the most recent phone event can feed this release, so a
            // previously interrupted long call cannot raise the hand again.
            let previous = begun
                .filter(|c| {
                    c.start_frame < r.start_frame
                        && matches!(c.action_id.as_str(), "phone_call" | END_PHONE_CALL)
                })
                .max_by_key(|c| (c.start_frame, c.action_id == END_PHONE_CALL))
                .filter(|c| {
                    c.action_id == "phone_call" && c.end_frame.saturating_add(1) >= r.start_frame
                });
            let phase = previous.map_or(0.0, |c| c.phase(r.start_frame.min(c.end_frame)));
            let (mut t, repeated) = r.gesture_phase(frame);
            if repeated || (previous.is_none() && r.start_frame > self.start_frame) {
                // Standalone gestures first bring the hand up from its current pose.
                t = if t < 0.35 {
                    1.0 - t / 0.35
                } else {
                    (t - 0.35) / 0.65
                };
            }
            end_phone_call(pose, t, phase);
        }
        if let Some(clip) = response {
            nod(pose, clip.gesture_phase(frame).0);
        }
    }
}

fn sample_keyframes(keys: &[Keyframe], frame: f32) -> Option<[f32; 3]> {
    if keys.is_empty() {
        return None;
    }
    if keys.len() == 1 || frame <= keys[0].frame as f32 {
        return Some(keys[0].value);
    }
    let last = &keys[keys.len() - 1];
    if frame >= last.frame as f32 {
        return Some(last.value);
    }
    for win in keys.windows(2) {
        let (a, b) = (&win[0], &win[1]);
        if frame >= a.frame as f32 && frame <= b.frame as f32 {
            let span = (b.frame.saturating_sub(a.frame)).max(1) as f32;
            let raw_t = ((frame - a.frame as f32) / span).clamp(0.0, 1.0);
            let t = match a.interp {
                Interpolation::Linear => raw_t,
                Interpolation::Bezier => smooth_bezier(raw_t),
            };
            return Some([
                a.value[0] + (b.value[0] - a.value[0]) * t,
                a.value[1] + (b.value[1] - a.value[1]) * t,
                a.value[2] + (b.value[2] - a.value[2]) * t,
            ]);
        }
    }
    Some(last.value)
}

#[derive(Clone, Debug)]
pub struct EvaluatedActor {
    pub entity: ActorEntity,
    pub transform: Transform3D,
    pub pose: PoseState,
    pub skeleton: SkeletonWorld,
}

#[derive(Clone, Debug)]
pub struct EvaluatedProp {
    pub entity: PropEntity,
    pub transform: Transform3D,
}

#[derive(Clone, Debug)]
pub struct EvaluatedCamera {
    pub entity: CameraEntity,
    pub eye: Vec3,
    pub target: Vec3,
    pub fov_deg: f32,
    pub aspect: StageAspect,
}

impl EvaluatedCamera {
    pub fn view_matrix(&self) -> Mat4 {
        let up = if self.entity.roll_deg.abs() > 0.01 {
            let r = self.entity.roll_deg.to_radians();
            Vec3::new(r.sin(), r.cos(), 0.0).normalized()
        } else {
            Vec3::Y
        };
        Mat4::look_at_rh(self.eye, self.target, up)
    }

    pub fn proj_matrix(&self, aspect_ratio: f32) -> Mat4 {
        Mat4::perspective_rh(self.fov_deg.to_radians(), aspect_ratio, 0.08, 220.0)
    }
}

#[derive(Clone, Debug)]
pub struct EvaluatedFrame {
    pub frame: u32,
    pub actors: Vec<EvaluatedActor>,
    pub props: Vec<EvaluatedProp>,
    pub cameras: Vec<EvaluatedCamera>,
    pub active_camera_id: Option<String>,
}

impl EvaluatedFrame {
    pub fn camera(&self, id: Option<&str>) -> Option<&EvaluatedCamera> {
        let target_id = id.or(self.active_camera_id.as_deref());
        target_id
            .and_then(|cid| self.cameras.iter().find(|c| c.entity.id == cid))
            .or_else(|| self.cameras.first())
    }
}

fn blend_pose(base: &PoseState, overlay: &PoseState) -> PoseState {
    let mut bone_euler_deg: BTreeMap<BoneId, [f32; 3]> = base.bone_euler_deg.clone();
    for (&bone, &rot) in &overlay.bone_euler_deg {
        bone_euler_deg.insert(bone, rot);
    }
    PoseState {
        preset_id: overlay.preset_id.clone(),
        bone_euler_deg,
        // A phone call moves only the upper body. Keeping the authored pelvis
        // offset prevents a seated actor from floating until the release.
        hip_offset_y: if overlay.preset_id == "phone_call" {
            base.hip_offset_y
        } else {
            overlay.hip_offset_y
        },
    }
}

pub fn evaluate_frame(scene: &StageScene, frame: u32) -> EvaluatedFrame {
    let f = frame as f32;
    let fps = scene.timeline.fps.max(1) as f32;
    let mut actor_positions = BTreeMap::<String, Vec3>::new();

    let mut actors = Vec::with_capacity(scene.actors.len());
    for actor in &scene.actors {
        let mut tr = actor.transform;
        if let Some(p) = scene.timeline.sample(&actor.id, AnimChannel::Position, f) {
            tr.position = p;
        }
        if let Some(r) = scene.timeline.sample(&actor.id, AnimChannel::Rotation, f) {
            tr.rotation_deg = r;
        }
        if let Some(s) = scene.timeline.sample(&actor.id, AnimChannel::Scale, f) {
            tr.scale = s;
        }

        let mut pose = actor.pose.clone();
        // Trajectory overrides position and optional heading + walk cycle.
        for path in &scene.trajectories {
            if path.target_entity.as_deref() == Some(actor.id.as_str())
                && path.points.len() >= 2
                && frame >= path.start_frame
                && frame <= path.end_frame
            {
                let span = path.end_frame.saturating_sub(path.start_frame).max(1) as f32;
                let u = ((f - path.start_frame as f32) / span).clamp(0.0, 1.0);
                let (pos, dir) = sample_spline(&path.points, path.closed, u);
                tr.position = pos.to_array();
                if path.auto_orient {
                    tr.rotation_deg[1] = dir.x.atan2(dir.z).to_degrees();
                }
                if path.walk_cycle {
                    let phase = ((f - path.start_frame as f32) / fps) * 1.15;
                    pose = blend_pose(&pose, &sample_action_pose("walk_cycle", phase));
                }
            }
        }
        scene
            .timeline
            .apply_actor_actions(&actor.id, frame, &mut pose);
        let skeleton = compute_skeleton_world(tr, actor.preset.height_m(), &pose);
        let focus = skeleton
            .positions
            .get(&BoneId::Chest)
            .copied()
            .unwrap_or_else(|| tr.pos() + Vec3::new(0.0, 1.2, 0.0));
        actor_positions.insert(actor.id.clone(), focus);
        actors.push(EvaluatedActor {
            entity: actor.clone(),
            transform: tr,
            pose,
            skeleton,
        });
    }

    let mut props = Vec::with_capacity(scene.props.len());
    for prop in &scene.props {
        let mut tr = prop.transform;
        if let Some(p) = scene.timeline.sample(&prop.id, AnimChannel::Position, f) {
            tr.position = p;
        }
        if let Some(r) = scene.timeline.sample(&prop.id, AnimChannel::Rotation, f) {
            tr.rotation_deg = r;
        }
        if let Some(s) = scene.timeline.sample(&prop.id, AnimChannel::Scale, f) {
            tr.scale = s;
        }
        for path in &scene.trajectories {
            if path.target_entity.as_deref() == Some(prop.id.as_str())
                && path.points.len() >= 2
                && frame >= path.start_frame
                && frame <= path.end_frame
            {
                let span = path.end_frame.saturating_sub(path.start_frame).max(1) as f32;
                let u = ((f - path.start_frame as f32) / span).clamp(0.0, 1.0);
                let (pos, dir) = sample_spline(&path.points, path.closed, u);
                tr.position = pos.to_array();
                if path.auto_orient {
                    tr.rotation_deg[1] = dir.x.atan2(dir.z).to_degrees();
                }
            }
        }
        props.push(EvaluatedProp {
            entity: prop.clone(),
            transform: tr,
        });
    }

    let mut cameras = Vec::with_capacity(scene.cameras.len());
    for cam in &scene.cameras {
        let mut eye = Vec3::from_array(
            scene
                .timeline
                .sample(&cam.id, AnimChannel::Position, f)
                .unwrap_or(cam.position),
        );
        for path in &scene.trajectories {
            if path.target_entity.as_deref() == Some(cam.id.as_str())
                && path.points.len() >= 2
                && frame >= path.start_frame
                && frame <= path.end_frame
            {
                let span = path.end_frame.saturating_sub(path.start_frame).max(1) as f32;
                let u = ((f - path.start_frame as f32) / span).clamp(0.0, 1.0);
                eye = sample_spline(&path.points, path.closed, u).0;
            }
        }
        let target = if let Some(aid) = &cam.look_at_actor {
            actor_positions
                .get(aid)
                .copied()
                .unwrap_or_else(|| Vec3::from_array(cam.target))
        } else {
            Vec3::from_array(
                scene
                    .timeline
                    .sample(&cam.id, AnimChannel::CameraTarget, f)
                    .unwrap_or(cam.target),
            )
        };
        let fov_deg = scene
            .timeline
            .sample(&cam.id, AnimChannel::CameraFov, f)
            .map_or(cam.fov_deg, |v| v[0])
            .clamp(12.0, 120.0);
        cameras.push(EvaluatedCamera {
            entity: cam.clone(),
            eye,
            target,
            fov_deg,
            aspect: cam.aspect,
        });
    }

    let active_camera_id = scene
        .timeline
        .active_cut_camera(frame)
        .map(str::to_owned)
        .or_else(|| scene.active_camera_id.clone())
        .or_else(|| cameras.first().map(|c| c.entity.id.clone()));

    EvaluatedFrame {
        frame,
        actors,
        props,
        cameras,
        active_camera_id,
    }
}
