//! 19-joint articulated humanoid rig, 16 Jimeng-aligned static pose presets,
//! procedural motion clips, Mixamo name mapping, and analytic 2-bone limb IK.
use crate::math::{Quat, Transform3D, Vec3, smooth_bezier};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BoneId {
    Hips,
    Spine,
    Chest,
    Neck,
    Head,
    LeftShoulder,
    LeftUpperArm,
    LeftLowerArm,
    LeftHand,
    RightShoulder,
    RightUpperArm,
    RightLowerArm,
    RightHand,
    LeftUpperLeg,
    LeftLowerLeg,
    LeftFoot,
    RightUpperLeg,
    RightLowerLeg,
    RightFoot,
}

impl BoneId {
    pub const ALL: [Self; 19] = [
        Self::Hips,
        Self::Spine,
        Self::Chest,
        Self::Neck,
        Self::Head,
        Self::LeftShoulder,
        Self::LeftUpperArm,
        Self::LeftLowerArm,
        Self::LeftHand,
        Self::RightShoulder,
        Self::RightUpperArm,
        Self::RightLowerArm,
        Self::RightHand,
        Self::LeftUpperLeg,
        Self::LeftLowerLeg,
        Self::LeftFoot,
        Self::RightUpperLeg,
        Self::RightLowerLeg,
        Self::RightFoot,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn parent(self) -> Option<Self> {
        match self {
            Self::Hips => None,
            Self::Spine => Some(Self::Hips),
            Self::Chest => Some(Self::Spine),
            Self::Neck => Some(Self::Chest),
            Self::Head => Some(Self::Neck),
            Self::LeftShoulder => Some(Self::Chest),
            Self::LeftUpperArm => Some(Self::LeftShoulder),
            Self::LeftLowerArm => Some(Self::LeftUpperArm),
            Self::LeftHand => Some(Self::LeftLowerArm),
            Self::RightShoulder => Some(Self::Chest),
            Self::RightUpperArm => Some(Self::RightShoulder),
            Self::RightLowerArm => Some(Self::RightUpperArm),
            Self::RightHand => Some(Self::RightLowerArm),
            Self::LeftUpperLeg => Some(Self::Hips),
            Self::LeftLowerLeg => Some(Self::LeftUpperLeg),
            Self::LeftFoot => Some(Self::LeftLowerLeg),
            Self::RightUpperLeg => Some(Self::Hips),
            Self::RightLowerLeg => Some(Self::RightUpperLeg),
            Self::RightFoot => Some(Self::RightLowerLeg),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hips => "骨盆",
            Self::Spine => "腰部",
            Self::Chest => "胸廓",
            Self::Neck => "颈部",
            Self::Head => "头部",
            Self::LeftShoulder => "左肩",
            Self::LeftUpperArm => "左上臂",
            Self::LeftLowerArm => "左前臂",
            Self::LeftHand => "左手",
            Self::RightShoulder => "右肩",
            Self::RightUpperArm => "右上臂",
            Self::RightLowerArm => "右前臂",
            Self::RightHand => "右手",
            Self::LeftUpperLeg => "左大腿",
            Self::LeftLowerLeg => "左小腿",
            Self::LeftFoot => "左脚",
            Self::RightUpperLeg => "右大腿",
            Self::RightLowerLeg => "右小腿",
            Self::RightFoot => "右脚",
        }
    }

    /// Relative local rest offset in normalized 1.70 m humanoid proportions.
    pub const fn rest_offset_norm(self) -> [f32; 3] {
        match self {
            Self::Hips => [0.0, 0.94, 0.0],
            Self::Spine => [0.0, 0.14, 0.0],
            Self::Chest => [0.0, 0.22, 0.0],
            Self::Neck => [0.0, 0.16, 0.0],
            Self::Head => [0.0, 0.11, 0.0],
            Self::LeftShoulder => [0.11, 0.11, 0.0],
            Self::LeftUpperArm => [0.09, -0.02, 0.0],
            Self::LeftLowerArm => [0.0, -0.28, 0.0],
            Self::LeftHand => [0.0, -0.26, 0.0],
            Self::RightShoulder => [-0.11, 0.11, 0.0],
            Self::RightUpperArm => [-0.09, -0.02, 0.0],
            Self::RightLowerArm => [0.0, -0.28, 0.0],
            Self::RightHand => [0.0, -0.26, 0.0],
            Self::LeftUpperLeg => [0.10, -0.04, 0.0],
            Self::LeftLowerLeg => [0.0, -0.43, 0.0],
            Self::LeftFoot => [0.0, -0.42, 0.0],
            Self::RightUpperLeg => [-0.10, -0.04, 0.0],
            Self::RightLowerLeg => [0.0, -0.43, 0.0],
            Self::RightFoot => [0.0, -0.42, 0.0],
        }
    }

    pub const fn ik_draggable(self) -> bool {
        matches!(
            self,
            Self::Head
                | Self::Chest
                | Self::LeftLowerArm
                | Self::LeftHand
                | Self::RightLowerArm
                | Self::RightHand
                | Self::LeftLowerLeg
                | Self::LeftFoot
                | Self::RightLowerLeg
                | Self::RightFoot
        )
    }
}

pub fn bone_from_mixamo(name: &str) -> Option<BoneId> {
    let bare = name
        .rsplit_once(':')
        .map_or(name, |(_, tail)| tail)
        .to_ascii_lowercase();
    Some(match bare.as_str() {
        "hips" | "pelvis" | "root" => BoneId::Hips,
        "spine" => BoneId::Spine,
        "spine1" | "spine2" | "chest" => BoneId::Chest,
        "neck" => BoneId::Neck,
        "head" => BoneId::Head,
        "leftshoulder" => BoneId::LeftShoulder,
        "leftarm" | "leftupperarm" => BoneId::LeftUpperArm,
        "leftforearm" | "leftlowerarm" => BoneId::LeftLowerArm,
        "lefthand" => BoneId::LeftHand,
        "rightshoulder" => BoneId::RightShoulder,
        "rightarm" | "rightupperarm" => BoneId::RightUpperArm,
        "rightforearm" | "rightlowerarm" => BoneId::RightLowerArm,
        "righthand" => BoneId::RightHand,
        "leftupleg" | "leftupperleg" | "leftthigh" => BoneId::LeftUpperLeg,
        "leftleg" | "leftlowerleg" | "leftcalf" => BoneId::LeftLowerLeg,
        "leftfoot" => BoneId::LeftFoot,
        "rightupleg" | "rightupperleg" | "rightthigh" => BoneId::RightUpperLeg,
        "rightleg" | "rightlowerleg" | "rightcalf" => BoneId::RightLowerLeg,
        "rightfoot" => BoneId::RightFoot,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct PoseState {
    pub preset_id: String,
    /// Per-bone local Euler degrees `[pitch_x, yaw_y, roll_z]`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bone_euler_deg: BTreeMap<BoneId, [f32; 3]>,
    pub hip_offset_y: f32,
}

impl Default for PoseState {
    fn default() -> Self {
        Self {
            preset_id: "stand".into(),
            bone_euler_deg: BTreeMap::new(),
            hip_offset_y: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct PosePreset {
    pub id: &'static str,
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct ActionPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub default_frames: u32,
    pub loops: bool,
}

pub(crate) const END_PHONE_CALL: &str = "end_phone_call";
pub(crate) const NOD: &str = "nod";

pub fn pose_presets() -> &'static [PosePreset] {
    &[
        PosePreset {
            id: "stand",
            name: "站立",
        },
        PosePreset {
            id: "t_pose",
            name: "T型",
        },
        PosePreset {
            id: "walk",
            name: "行走",
        },
        PosePreset {
            id: "run",
            name: "跑步",
        },
        PosePreset {
            id: "sit",
            name: "坐姿",
        },
        PosePreset {
            id: "squat",
            name: "蹲下",
        },
        PosePreset {
            id: "kneel_one",
            name: "单膝跪",
        },
        PosePreset {
            id: "kneel_both",
            name: "双膝跪",
        },
        PosePreset {
            id: "lean",
            name: "倚靠",
        },
        PosePreset {
            id: "bow",
            name: "鞠躬",
        },
        PosePreset {
            id: "think",
            name: "思考",
        },
        PosePreset {
            id: "fight",
            name: "格斗",
        },
        PosePreset {
            id: "kick",
            name: "踢球",
        },
        PosePreset {
            id: "throw",
            name: "投掷",
        },
        PosePreset {
            id: "push",
            name: "推进",
        },
        PosePreset {
            id: "wave",
            name: "招手",
        },
    ]
}

pub fn action_presets() -> &'static [ActionPreset] {
    &[
        ActionPreset {
            id: "idle_breath",
            name: "站立待机",
            default_frames: 90,
            loops: true,
        },
        ActionPreset {
            id: "walk_cycle",
            name: "行走循环",
            default_frames: 36,
            loops: true,
        },
        ActionPreset {
            id: "run_cycle",
            name: "快跑循环",
            default_frames: 24,
            loops: true,
        },
        ActionPreset {
            id: "sit_talk",
            name: "坐姿交谈",
            default_frames: 90,
            loops: true,
        },
        ActionPreset {
            id: "phone_call",
            name: "接打电话",
            default_frames: 90,
            loops: true,
        },
        ActionPreset {
            id: "hand_document",
            name: "递交文件",
            default_frames: 60,
            loops: false,
        },
        ActionPreset {
            id: "wave_hand",
            name: "挥手示意",
            default_frames: 48,
            loops: true,
        },
        ActionPreset {
            id: "turn_around",
            name: "回身转向",
            default_frames: 45,
            loops: false,
        },
        ActionPreset {
            id: END_PHONE_CALL,
            name: "放下电话",
            default_frames: 45,
            loops: false,
        },
        ActionPreset {
            id: NOD,
            name: "点头回应",
            default_frames: 29,
            loops: false,
        },
    ]
}

pub fn preset_pose_state(id: &str) -> PoseState {
    let mut b = BTreeMap::new();
    let mut hip_y = 0.0f32;
    match id {
        "t_pose" => {
            b.insert(BoneId::LeftUpperArm, [0.0, 0.0, 86.0]);
            b.insert(BoneId::RightUpperArm, [0.0, 0.0, -86.0]);
        }
        "walk" => {
            b.insert(BoneId::LeftUpperLeg, [-26.0, 0.0, 0.0]);
            b.insert(BoneId::LeftLowerLeg, [16.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperLeg, [22.0, 0.0, 0.0]);
            b.insert(BoneId::RightLowerLeg, [24.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [20.0, 0.0, 6.0]);
            b.insert(BoneId::LeftLowerArm, [-18.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperArm, [-24.0, 0.0, -6.0]);
            b.insert(BoneId::RightLowerArm, [-22.0, 0.0, 0.0]);
            hip_y = -0.03;
        }
        "run" => {
            b.insert(BoneId::Spine, [14.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperLeg, [-52.0, 0.0, 0.0]);
            b.insert(BoneId::LeftLowerLeg, [58.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperLeg, [38.0, 0.0, 0.0]);
            b.insert(BoneId::RightLowerLeg, [68.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [44.0, 0.0, 10.0]);
            b.insert(BoneId::LeftLowerArm, [-78.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperArm, [-52.0, 0.0, -10.0]);
            b.insert(BoneId::RightLowerArm, [-84.0, 0.0, 0.0]);
            hip_y = -0.09;
        }
        "sit" => {
            b.insert(BoneId::LeftUpperLeg, [-88.0, 5.0, 0.0]);
            b.insert(BoneId::LeftLowerLeg, [88.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperLeg, [-88.0, -5.0, 0.0]);
            b.insert(BoneId::RightLowerLeg, [88.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-24.0, 0.0, 8.0]);
            b.insert(BoneId::LeftLowerArm, [-46.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperArm, [-24.0, 0.0, -8.0]);
            b.insert(BoneId::RightLowerArm, [-46.0, 0.0, 0.0]);
            hip_y = -0.44;
        }
        "squat" => {
            b.insert(BoneId::Spine, [22.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperLeg, [-108.0, 10.0, 0.0]);
            b.insert(BoneId::LeftLowerLeg, [120.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperLeg, [-108.0, -10.0, 0.0]);
            b.insert(BoneId::RightLowerLeg, [120.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-38.0, 0.0, 12.0]);
            b.insert(BoneId::RightUpperArm, [-38.0, 0.0, -12.0]);
            hip_y = -0.42;
        }
        "kneel_one" => {
            b.insert(BoneId::Spine, [8.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperLeg, [-82.0, 0.0, 0.0]);
            b.insert(BoneId::LeftLowerLeg, [86.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperLeg, [6.0, 0.0, 0.0]);
            b.insert(BoneId::RightLowerLeg, [92.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-22.0, 0.0, 14.0]);
            b.insert(BoneId::RightUpperArm, [-34.0, 0.0, -14.0]);
            hip_y = -0.36;
        }
        "kneel_both" => {
            b.insert(BoneId::LeftLowerLeg, [95.0, 0.0, 0.0]);
            b.insert(BoneId::RightLowerLeg, [95.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-12.0, 0.0, 6.0]);
            b.insert(BoneId::RightUpperArm, [-12.0, 0.0, -6.0]);
            hip_y = -0.38;
        }
        "lean" => {
            b.insert(BoneId::Spine, [-12.0, 8.0, 4.0]);
            b.insert(BoneId::LeftUpperLeg, [-14.0, 0.0, 4.0]);
            b.insert(BoneId::RightUpperLeg, [10.0, 0.0, -4.0]);
            b.insert(BoneId::LeftUpperArm, [-18.0, 0.0, 18.0]);
            b.insert(BoneId::LeftLowerArm, [-68.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperArm, [12.0, 0.0, -12.0]);
        }
        "bow" => {
            b.insert(BoneId::Spine, [34.0, 0.0, 0.0]);
            b.insert(BoneId::Chest, [24.0, 0.0, 0.0]);
            b.insert(BoneId::Head, [16.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-32.0, 0.0, 4.0]);
            b.insert(BoneId::RightUpperArm, [-32.0, 0.0, -4.0]);
        }
        "think" => {
            b.insert(BoneId::Head, [10.0, -12.0, 6.0]);
            b.insert(BoneId::RightUpperArm, [-64.0, 16.0, -18.0]);
            b.insert(BoneId::RightLowerArm, [-108.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-30.0, -18.0, 12.0]);
            b.insert(BoneId::LeftLowerArm, [-84.0, 0.0, 0.0]);
        }
        "fight" => {
            b.insert(BoneId::Hips, [0.0, -28.0, 0.0]);
            b.insert(BoneId::Spine, [10.0, 12.0, 0.0]);
            b.insert(BoneId::LeftUpperLeg, [-26.0, 0.0, 8.0]);
            b.insert(BoneId::LeftLowerLeg, [24.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperLeg, [18.0, 0.0, -8.0]);
            b.insert(BoneId::RightLowerLeg, [22.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-76.0, -18.0, 14.0]);
            b.insert(BoneId::LeftLowerArm, [-88.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperArm, [-68.0, 18.0, -14.0]);
            b.insert(BoneId::RightLowerArm, [-96.0, 0.0, 0.0]);
            hip_y = -0.06;
        }
        "kick" => {
            b.insert(BoneId::Spine, [-14.0, 18.0, 0.0]);
            b.insert(BoneId::RightUpperLeg, [-86.0, 0.0, -6.0]);
            b.insert(BoneId::RightLowerLeg, [14.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-24.0, 0.0, 46.0]);
            b.insert(BoneId::RightUpperArm, [28.0, 0.0, -34.0]);
        }
        "throw" => {
            b.insert(BoneId::Spine, [8.0, -24.0, 0.0]);
            b.insert(BoneId::RightUpperArm, [-128.0, -22.0, -34.0]);
            b.insert(BoneId::RightLowerArm, [-48.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-52.0, 26.0, 18.0]);
        }
        "push" => {
            b.insert(BoneId::Spine, [18.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperArm, [-82.0, -8.0, 10.0]);
            b.insert(BoneId::LeftLowerArm, [-18.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperArm, [-82.0, 8.0, -10.0]);
            b.insert(BoneId::RightLowerArm, [-18.0, 0.0, 0.0]);
            b.insert(BoneId::LeftUpperLeg, [-24.0, 0.0, 0.0]);
            b.insert(BoneId::RightUpperLeg, [24.0, 0.0, 0.0]);
        }
        "wave" => {
            b.insert(BoneId::Head, [-4.0, 8.0, 6.0]);
            b.insert(BoneId::RightUpperArm, [-122.0, 0.0, -48.0]);
            b.insert(BoneId::RightLowerArm, [-42.0, 0.0, -22.0]);
            b.insert(BoneId::LeftUpperArm, [4.0, 0.0, 10.0]);
        }
        _ => {
            b.insert(BoneId::LeftUpperArm, [0.0, 0.0, 7.0]);
            b.insert(BoneId::RightUpperArm, [0.0, 0.0, -7.0]);
        }
    }
    PoseState {
        preset_id: id.into(),
        bone_euler_deg: b,
        hip_offset_y: hip_y,
    }
}

/// Pitch the chin first, then let the neck follow. Never reset the actor's
/// authored yaw, seated hip height, or a simultaneous arm gesture.
pub(crate) fn nod(pose: &mut PoseState, t: f32) {
    if t <= 0.0 || t >= 1.0 {
        return;
    }
    let dip = |down: f32, hold: f32| {
        smooth_bezier(t / down) * (1.0 - smooth_bezier((t - hold) / (1.0 - hold)))
    };
    for (joint, angle) in [
        (BoneId::Head, 19.0 * dip(0.34, 0.44)),
        (BoneId::Neck, 13.0 * dip(0.40, 0.49)),
    ] {
        pose.bone_euler_deg.entry(joint).or_default()[0] += angle;
    }
    pose.preset_id = NOD.into();
}

/// The incoming phone pose is sampled at the cut, even when scrubbing backwards.
/// Relax the shoulder before the elbow so that the wrist clears the desktop.
pub(crate) fn end_phone_call(pose: &mut PoseState, t: f32, phone_phase: f32) {
    if t >= 1.0 {
        return;
    }
    let incoming = sample_action_pose("phone_call", phone_phase);
    for (bone, start) in incoming.bone_euler_deg {
        let progress = match bone {
            BoneId::Head => smooth_bezier((t - 0.18) / 0.65),
            BoneId::RightUpperArm => smooth_bezier(t / 0.90),
            BoneId::RightLowerArm => smooth_bezier((t - 0.11) / 0.89),
            _ => smooth_bezier(t),
        };
        if progress < 1.0 {
            let rest = pose.bone_euler_deg.entry(bone).or_default();
            for (angle, from) in rest.iter_mut().zip(start) {
                *angle = from + (*angle - from) * progress;
            }
        }
    }
    let wrist = pose.bone_euler_deg.entry(BoneId::RightHand).or_default();
    wrist[0] -= 6.0 * (std::f32::consts::PI * t).sin().powi(2);
    pose.preset_id = END_PHONE_CALL.into();
}

/// Evaluate a procedural action clip overlay at normalized phase in [0, 1].
pub fn sample_action_pose(action_id: &str, phase_01: f32) -> PoseState {
    let mut base = PoseState::default();
    let p = phase_01.rem_euclid(1.0);
    let tau = std::f32::consts::TAU * p;
    let s = tau.sin();
    let c = tau.cos();
    match action_id {
        NOD => nod(&mut base, phase_01),
        END_PHONE_CALL => {
            base = preset_pose_state("stand");
            end_phone_call(&mut base, phase_01, 0.0);
        }
        "walk_cycle" => {
            base.preset_id = "walk_cycle".into();
            base.hip_offset_y = -0.025 + 0.02 * (tau * 2.0).sin().abs();
            base.bone_euler_deg
                .insert(BoneId::Hips, [0.0, s * 6.0, c * 2.5]);
            base.bone_euler_deg
                .insert(BoneId::LeftUpperLeg, [s * 30.0, 0.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::LeftLowerLeg, [(c.max(0.0)) * 42.0 + 6.0, 0.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::RightUpperLeg, [-s * 30.0, 0.0, 0.0]);
            base.bone_euler_deg.insert(
                BoneId::RightLowerLeg,
                [((-c).max(0.0)) * 42.0 + 6.0, 0.0, 0.0],
            );
            base.bone_euler_deg
                .insert(BoneId::LeftUpperArm, [-s * 24.0, 0.0, 8.0]);
            base.bone_euler_deg.insert(
                BoneId::LeftLowerArm,
                [-16.0 - (-s).max(0.0) * 18.0, 0.0, 0.0],
            );
            base.bone_euler_deg
                .insert(BoneId::RightUpperArm, [s * 24.0, 0.0, -8.0]);
            base.bone_euler_deg
                .insert(BoneId::RightLowerArm, [-16.0 - s.max(0.0) * 18.0, 0.0, 0.0]);
        }
        "run_cycle" => {
            base.preset_id = "run_cycle".into();
            base.hip_offset_y = -0.07 + 0.05 * (tau * 2.0).sin().abs();
            base.bone_euler_deg
                .insert(BoneId::Spine, [14.0, -s * 8.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::LeftUpperLeg, [s * 54.0 - 8.0, 0.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::LeftLowerLeg, [24.0 + c.max(0.0) * 68.0, 0.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::RightUpperLeg, [-s * 54.0 - 8.0, 0.0, 0.0]);
            base.bone_euler_deg.insert(
                BoneId::RightLowerLeg,
                [24.0 + (-c).max(0.0) * 68.0, 0.0, 0.0],
            );
            base.bone_euler_deg
                .insert(BoneId::LeftUpperArm, [-s * 48.0, 0.0, 10.0]);
            base.bone_euler_deg
                .insert(BoneId::LeftLowerArm, [-78.0, 0.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::RightUpperArm, [s * 48.0, 0.0, -10.0]);
            base.bone_euler_deg
                .insert(BoneId::RightLowerArm, [-78.0, 0.0, 0.0]);
        }
        "sit_talk" => {
            base = preset_pose_state("sit");
            base.preset_id = "sit_talk".into();
            base.bone_euler_deg
                .insert(BoneId::Head, [s * 6.0, c * 10.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::RightUpperArm, [-36.0 + s * 10.0, 8.0, -10.0]);
            base.bone_euler_deg
                .insert(BoneId::RightLowerArm, [-58.0 + c * 14.0, 0.0, 0.0]);
        }
        "phone_call" => {
            base.preset_id = "phone_call".into();
            base.bone_euler_deg
                .insert(BoneId::Head, [4.0 + s * 3.0, -6.0, 5.0]);
            base.bone_euler_deg
                .insert(BoneId::RightUpperArm, [-78.0, 12.0, -24.0]);
            base.bone_euler_deg
                .insert(BoneId::RightLowerArm, [-118.0, 0.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::LeftUpperArm, [-8.0 + c * 4.0, 0.0, 8.0]);
        }
        "hand_document" => {
            let reach = (p * 1.4).clamp(0.0, 1.0);
            base.preset_id = "hand_document".into();
            base.bone_euler_deg
                .insert(BoneId::Spine, [reach * 10.0, 0.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::RightUpperArm, [-reach * 72.0, reach * 8.0, -8.0]);
            base.bone_euler_deg
                .insert(BoneId::RightLowerArm, [-24.0 + reach * 10.0, 0.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::LeftUpperArm, [-reach * 54.0, -reach * 8.0, 8.0]);
        }
        "wave_hand" => {
            base = preset_pose_state("wave");
            base.preset_id = "wave_hand".into();
            base.bone_euler_deg
                .insert(BoneId::RightLowerArm, [-38.0, 0.0, -18.0 + s * 28.0]);
        }
        "turn_around" => {
            base.preset_id = "turn_around".into();
            base.bone_euler_deg
                .insert(BoneId::Hips, [0.0, p.clamp(0.0, 1.0) * 180.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::Head, [0.0, s * 18.0, 0.0]);
        }
        _ => {
            base.preset_id = "idle_breath".into();
            base.bone_euler_deg
                .insert(BoneId::Chest, [s * 2.5, 0.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::Head, [-s * 1.5, c * 4.0, 0.0]);
            base.bone_euler_deg
                .insert(BoneId::LeftUpperArm, [0.0, 0.0, 7.0 + s * 2.0]);
            base.bone_euler_deg
                .insert(BoneId::RightUpperArm, [0.0, 0.0, -7.0 - s * 2.0]);
        }
    }
    base
}

/// Zero-allocation fixed-size 19-bone lookup table matching `BoneId::ALL`.
#[derive(Clone, Debug)]
pub struct BoneArray<T>([T; 19]);

impl<T> BoneArray<T> {
    #[inline]
    pub fn get(&self, bone: &BoneId) -> Option<&T> {
        Some(&self.0[bone.index()])
    }
}

impl<T> std::ops::Index<&BoneId> for BoneArray<T> {
    type Output = T;
    #[inline]
    fn index(&self, bone: &BoneId) -> &Self::Output {
        &self.0[bone.index()]
    }
}

#[derive(Clone, Debug)]
pub struct SkeletonWorld {
    pub positions: BoneArray<Vec3>,
    pub rotations: BoneArray<Quat>,
    pub height_scale: f32,
}

pub fn compute_skeleton_world(
    transform: Transform3D,
    height_m: f32,
    pose: &PoseState,
) -> SkeletonWorld {
    let height_scale = (height_m / 1.70).clamp(0.4, 2.0);
    let root_mat = transform.matrix();
    let root_rot = transform.quat();
    let mut positions = [Vec3::ZERO; 19];
    let mut rotations = [Quat::IDENTITY; 19];
    let mut local_pos = [Vec3::ZERO; 19];
    let mut local_rot = [Quat::IDENTITY; 19];

    for bone in BoneId::ALL {
        let idx = bone.index();
        let mut off = Vec3::from_array(bone.rest_offset_norm()) * height_scale;
        if bone == BoneId::Hips {
            off.y += pose.hip_offset_y * height_scale;
        }
        let euler = pose.bone_euler_deg.get(&bone).copied().unwrap_or([0.0; 3]);
        let q = Quat::from_euler_deg(euler);
        let (lp, lr) = match bone.parent() {
            None => (off, q),
            Some(parent) => {
                let pi = parent.index();
                let pp = local_pos[pi];
                let pr = local_rot[pi];
                (pp + pr.rotate(off), pr.mul_quat(q).normalized())
            }
        };
        local_pos[idx] = lp;
        local_rot[idx] = lr;
        positions[idx] = root_mat.transform_point(lp);
        rotations[idx] = root_rot.mul_quat(lr).normalized();
    }
    SkeletonWorld {
        positions: BoneArray(positions),
        rotations: BoneArray(rotations),
        height_scale,
    }
}

/// Analytic 2-bone IK updating upper/lower limb Euler angles in `pose` so `effector`
/// reaches `target_world` cleanly with natural elbow/knee bend direction.
pub fn solve_limb_ik(
    transform: Transform3D,
    height_m: f32,
    pose: &mut PoseState,
    effector: BoneId,
    target_world: Vec3,
) -> bool {
    let (upper, lower, pole_local) = match effector {
        BoneId::LeftHand | BoneId::LeftLowerArm => (
            BoneId::LeftUpperArm,
            BoneId::LeftLowerArm,
            Vec3::new(0.2, -0.1, -1.0),
        ),
        BoneId::RightHand | BoneId::RightLowerArm => (
            BoneId::RightUpperArm,
            BoneId::RightLowerArm,
            Vec3::new(-0.2, -0.1, -1.0),
        ),
        BoneId::LeftFoot | BoneId::LeftLowerLeg => (
            BoneId::LeftUpperLeg,
            BoneId::LeftLowerLeg,
            Vec3::new(0.05, 0.0, 1.0),
        ),
        BoneId::RightFoot | BoneId::RightLowerLeg => (
            BoneId::RightUpperLeg,
            BoneId::RightLowerLeg,
            Vec3::new(-0.05, 0.0, 1.0),
        ),
        BoneId::Head | BoneId::Chest => {
            let world = compute_skeleton_world(transform, height_m, pose);
            let origin = world.positions[&BoneId::Chest];
            let delta = target_world - origin;
            if delta.length() < 1e-4 {
                return false;
            }
            let inv = Quat::from_euler_deg(transform.rotation_deg.map(|v| -v));
            let local = inv.rotate(delta).normalized();
            let yaw = local.x.atan2(local.z).to_degrees().clamp(-65.0, 65.0);
            let pitch = (-local.y.asin().to_degrees()).clamp(-45.0, 45.0);
            pose.bone_euler_deg.insert(effector, [pitch, yaw, 0.0]);
            return true;
        }
        _ => return false,
    };

    let skel = compute_skeleton_world(transform, height_m, pose);
    let root_pos = skel.positions[&upper];
    let mid_pos = skel.positions[&lower];
    let end_pos = skel.positions[&effector];
    let l1 = root_pos.distance(mid_pos).max(0.05);
    let l2 = if effector == lower {
        0.01
    } else {
        mid_pos.distance(end_pos).max(0.05)
    };
    let to_target = target_world - root_pos;
    let dist = to_target
        .length()
        .clamp((l1 - l2).abs() + 0.02, l1 + l2 - 0.005);
    let dir_world = to_target.normalized();
    let inv_root = Quat::from_euler_deg(transform.rotation_deg.map(|v| -v));
    let dir_local = inv_root.rotate(dir_world).normalized();

    let cos_a = ((l1 * l1 + dist * dist - l2 * l2) / (2.0 * l1 * dist)).clamp(-1.0, 1.0);
    let cos_b = ((l1 * l1 + l2 * l2 - dist * dist) / (2.0 * l1 * l2)).clamp(-1.0, 1.0);
    let bend_upper = cos_a.acos();
    let bend_knee = std::f32::consts::PI - cos_b.acos();

    let pole = pole_local.normalized();
    let side = dir_local.cross(pole);
    let bend_dir = if side.length_sq() > 1e-5 {
        side.normalized().cross(dir_local).normalized()
    } else {
        pole
    };
    let upper_dir = (dir_local * bend_upper.cos() + bend_dir * bend_upper.sin()).normalized();

    // Rest limb hangs straight down (-Y). Derive pitch/roll from upper_dir.
    let pitch = (-upper_dir.z)
        .atan2(-upper_dir.y)
        .to_degrees()
        .clamp(-145.0, 145.0);
    let roll = upper_dir
        .x
        .atan2((upper_dir.y * upper_dir.y + upper_dir.z * upper_dir.z).sqrt())
        .to_degrees()
        .clamp(-110.0, 110.0);
    let knee_sign = if matches!(lower, BoneId::LeftLowerArm | BoneId::RightLowerArm) {
        -1.0
    } else {
        1.0
    };
    pose.bone_euler_deg.insert(upper, [pitch, 0.0, roll]);
    pose.bone_euler_deg.insert(
        lower,
        [
            knee_sign * bend_knee.to_degrees().clamp(0.0, 145.0),
            0.0,
            0.0,
        ],
    );
    true
}
