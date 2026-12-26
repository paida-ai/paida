//! Portable 3D Director Stage scene model, calibration layer, and immutable snapshots.
use crate::{
    math::{Transform3D, Vec3},
    rig::PoseState,
    timeline::StageTimeline,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const SCENE_SCHEMA_VERSION: u32 = 1;
pub const MAX_ENTITIES: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StageAspect {
    #[default]
    Wide,
    Vertical,
    Square,
}

impl StageAspect {
    pub const fn size(self) -> [u32; 2] {
        match self {
            Self::Wide => [1920, 1080],
            Self::Vertical => [1080, 1920],
            Self::Square => [1440, 1440],
        }
    }
    pub const fn preview_video_size(self) -> [u32; 2] {
        match self {
            Self::Wide => [1280, 720],
            Self::Vertical => [720, 1280],
            Self::Square => [960, 960],
        }
    }
    pub fn ratio(self) -> f32 {
        let [w, h] = self.size();
        w as f32 / h as f32
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Wide => "16∶9",
            Self::Vertical => "9∶16",
            Self::Square => "1∶1",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GeometrySource {
    #[default]
    Manual,
    Inferred,
    Measured,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundMode {
    #[default]
    Color,
    Image,
    Panorama,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct LightSpec {
    pub enabled: bool,
    pub intensity: f32,
    pub color: [u8; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

impl Default for LightSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: 1.0,
            color: [255, 255, 255],
            yaw_deg: 32.0,
            pitch_deg: 38.0,
        }
    }
}

impl LightSpec {
    pub fn direction(&self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        let pitch = self.pitch_deg.clamp(-85.0, 85.0).to_radians();
        let cp = pitch.cos();
        Vec3::new(cp * yaw.sin(), pitch.sin(), cp * yaw.cos()).normalized()
    }
}

fn default_one() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_ground_color() -> [u8; 3] {
    [36, 36, 36]
}

fn default_exposure() -> f32 {
    1.05
}

fn default_rim_light() -> LightSpec {
    LightSpec {
        enabled: true,
        intensity: 0.95,
        color: [224, 232, 255],
        yaw_deg: 162.0,
        pitch_deg: 28.0,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct EnvironmentSpec {
    pub bg_mode: BackgroundMode,
    pub bg_color: [u8; 3],
    #[serde(default = "default_ground_color")]
    pub ground_color: [u8; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_source_node: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(with = "crate::paths::optional")]
    #[schemars(with = "Option<String>")]
    pub bg_image: Option<PathBuf>,
    pub ground_visible: bool,
    pub ground_snap: bool,
    pub ground_opacity: f32,
    pub ground_height: f32,
    #[serde(default = "default_exposure")]
    pub exposure: f32,
    #[serde(default = "default_true")]
    pub shadows_enabled: bool,
    pub key_light: LightSpec,
    pub fill_light: LightSpec,
    #[serde(default = "default_rim_light")]
    pub rim_light: LightSpec,
    pub show_labels: bool,
    pub show_skeleton: bool,
}

impl Default for EnvironmentSpec {
    fn default() -> Self {
        Self {
            bg_mode: BackgroundMode::Color,
            bg_color: [23, 23, 23],
            ground_color: default_ground_color(),
            bg_source_node: None,
            bg_image: None,
            ground_visible: true,
            ground_snap: true,
            ground_opacity: 0.50,
            ground_height: 0.0,
            exposure: 1.05,
            shadows_enabled: true,
            key_light: LightSpec {
                enabled: true,
                intensity: 1.35,
                color: [255, 255, 255],
                yaw_deg: -34.0,
                pitch_deg: 51.0,
            },
            fill_light: LightSpec {
                enabled: true,
                intensity: 0.62,
                color: [224, 230, 248],
                yaw_deg: 145.0,
                pitch_deg: 22.0,
            },
            rim_light: default_rim_light(),
            show_labels: true,
            show_skeleton: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RoomBounds {
    pub width_m: f32,
    pub depth_m: f32,
    pub height_m: f32,
    pub source: GeometrySource,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MeasuredConstraint {
    pub id: String,
    pub label: String,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub distance_m: f32,
    pub source: GeometrySource,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CalibrationLayer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<RoomBounds>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measurements: Vec<MeasuredConstraint>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActorPreset {
    #[default]
    AdultFemale,
    AdultMale,
    Girl,
    Boy,
    Crowd,
    ChildMale,
    ChildFemale,
    SlimMale,
    SlimFemale,
    AthleticMale,
    AthleticFemale,
    HeavyMale,
    HeavyFemale,
}

impl ActorPreset {
    pub const fn height_m(self) -> f32 {
        match self {
            Self::AdultFemale => 1.66,
            Self::AdultMale => 1.78,
            Self::Girl => 1.48,
            Self::Boy => 1.54,
            Self::ChildMale => 1.18,
            Self::ChildFemale => 1.14,
            Self::SlimMale => 1.80,
            Self::SlimFemale => 1.68,
            Self::AthleticMale => 1.84,
            Self::AthleticFemale => 1.72,
            Self::HeavyMale => 1.76,
            Self::HeavyFemale => 1.65,
            Self::Crowd => 1.70,
        }
    }

    /// Returns `[shoulder_scale, torso_depth_scale, limb_girth_scale]` for sculpting
    /// visually distinct silhouettes across all 12 Jimeng body-type presets.
    pub const fn body_factors(self) -> [f32; 3] {
        match self {
            Self::AdultMale => [1.10, 1.04, 1.04],
            Self::AdultFemale => [0.92, 0.92, 0.92],
            Self::Boy => [0.94, 0.92, 0.90],
            Self::Girl => [0.86, 0.86, 0.86],
            Self::ChildMale => [0.90, 0.94, 0.96],
            Self::ChildFemale => [0.86, 0.90, 0.92],
            Self::SlimMale => [0.96, 0.84, 0.82],
            Self::SlimFemale => [0.84, 0.80, 0.80],
            Self::AthleticMale => [1.26, 1.18, 1.18],
            Self::AthleticFemale => [1.04, 1.02, 1.04],
            Self::HeavyMale => [1.22, 1.36, 1.24],
            Self::HeavyFemale => [1.06, 1.28, 1.18],
            Self::Crowd => [1.00, 1.00, 1.00],
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AdultFemale => "女性 · 标准",
            Self::AdultMale => "男性 · 标准",
            Self::Girl => "女性 · 少年",
            Self::Boy => "男性 · 少年",
            Self::ChildMale => "男性 · 儿童",
            Self::ChildFemale => "女性 · 儿童",
            Self::SlimMale => "男性 · 纤瘦",
            Self::SlimFemale => "女性 · 纤瘦",
            Self::AthleticMale => "男性 · 健壮",
            Self::AthleticFemale => "女性 · 健壮",
            Self::HeavyMale => "男性 · 丰腴",
            Self::HeavyFemale => "女性 · 丰腴",
            Self::Crowd => "群众角色",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ActorEntity {
    pub id: String,
    pub name: String,
    pub preset: ActorPreset,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(with = "crate::paths::optional")]
    #[schemars(with = "Option<String>")]
    pub model_asset: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_node: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outfit_label: Option<String>,
    pub color_index: u8,
    #[serde(default = "default_one")]
    pub opacity: f32,
    #[serde(default = "default_true")]
    pub auto_orient_path: bool,
    pub transform: Transform3D,
    pub pose: PoseState,
    pub visible: bool,
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
}

impl Default for ActorEntity {
    fn default() -> Self {
        Self {
            id: "actor-1".into(),
            name: "角色1".into(),
            preset: ActorPreset::AdultFemale,
            model_asset: None,
            character_node: None,
            outfit_label: None,
            color_index: 0,
            opacity: 1.0,
            auto_orient_path: true,
            transform: Transform3D::default(),
            pose: PoseState::default(),
            visible: true,
            locked: false,
            group_id: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PropShape {
    #[default]
    Box,
    Cuboid,
    Cylinder,
    Sphere,
    Cone,
    Pyramid,
    Torus,
    Capsule,
    Plane,
    Disc,
    Arch,
    Wall,
    Door,
    Window,
    Desk,
    Chair,
    Sofa,
    RoundTable,
    Bed,
    Pillar,
    Tree,
    Car,
    Bench,
    Stairs,
    GlbModel,
}

impl PropShape {
    pub const fn default_dimensions(self) -> [f32; 3] {
        match self {
            Self::Box => [0.85, 0.85, 0.85],
            Self::Cuboid => [1.3, 0.75, 0.75],
            Self::Cylinder => [0.65, 1.15, 0.65],
            Self::Sphere => [0.85, 0.85, 0.85],
            Self::Cone => [0.8, 1.1, 0.8],
            Self::Pyramid => [0.9, 1.05, 0.9],
            Self::Torus => [0.95, 0.34, 0.95],
            Self::Capsule => [0.5, 1.25, 0.5],
            Self::Plane => [1.8, 0.04, 1.8],
            Self::Disc => [1.2, 0.08, 1.2],
            Self::Arch => [1.4, 1.35, 0.32],
            Self::Wall => [4.0, 2.8, 0.18],
            Self::Door => [0.95, 2.1, 0.12],
            Self::Window => [1.8, 1.4, 0.14],
            Self::Desk => [1.5, 0.75, 0.75],
            Self::Chair => [0.55, 0.88, 0.55],
            Self::Sofa => [2.1, 0.88, 0.92],
            Self::RoundTable => [1.1, 0.75, 1.1],
            Self::Bed => [1.8, 0.58, 2.1],
            Self::Pillar => [0.48, 2.8, 0.48],
            Self::Tree => [1.8, 3.5, 1.8],
            Self::Car => [1.85, 1.48, 4.3],
            Self::Bench => [1.65, 0.85, 0.62],
            Self::Stairs => [1.6, 1.2, 2.0],
            Self::GlbModel => [1.0, 1.0, 1.0],
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Box => "立方体",
            Self::Cuboid => "长方体",
            Self::Cylinder => "圆柱体",
            Self::Sphere => "球体",
            Self::Cone => "圆锥体",
            Self::Pyramid => "四棱锥",
            Self::Torus => "圆环体",
            Self::Capsule => "胶囊体",
            Self::Plane => "基础平面",
            Self::Disc => "圆盘",
            Self::Arch => "半圆弧",
            Self::Wall => "墙体",
            Self::Door => "门",
            Self::Window => "窗",
            Self::Desk => "长桌",
            Self::Chair => "椅子",
            Self::Sofa => "沙发",
            Self::RoundTable => "圆桌",
            Self::Bed => "床",
            Self::Pillar => "立柱",
            Self::Tree => "小树",
            Self::Car => "轿车",
            Self::Bench => "长椅",
            Self::Stairs => "台阶",
            Self::GlbModel => "3D 模型",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct PropEntity {
    pub id: String,
    pub name: String,
    pub shape: PropShape,
    pub dimensions: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(with = "crate::paths::optional")]
    #[schemars(with = "Option<String>")]
    pub model_asset: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_node: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_label: Option<String>,
    pub color_index: u8,
    #[serde(default = "default_one")]
    pub opacity: f32,
    pub source: GeometrySource,
    pub transform: Transform3D,
    pub visible: bool,
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
}

impl Default for PropEntity {
    fn default() -> Self {
        Self {
            id: "prop-1".into(),
            name: "道具1".into(),
            shape: PropShape::Desk,
            dimensions: PropShape::Desk.default_dimensions(),
            model_asset: None,
            material_node: None,
            material_label: None,
            color_index: 1,
            opacity: 1.0,
            source: GeometrySource::Manual,
            transform: Transform3D::default(),
            visible: true,
            locked: false,
            group_id: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct CameraEntity {
    pub id: String,
    pub name: String,
    pub position: [f32; 3],
    pub target: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_at_actor: Option<String>,
    pub fov_deg: f32,
    pub aspect: StageAspect,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    pub roll_deg: f32,
    pub visible: bool,
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
}

impl Default for CameraEntity {
    fn default() -> Self {
        Self {
            id: "cam-1".into(),
            name: "机位 1".into(),
            position: [0.0, 1.55, 4.4],
            target: [0.0, 1.05, 0.0],
            look_at_actor: None,
            fov_deg: 46.0,
            aspect: StageAspect::Wide,
            preset_id: Some("front_medium".into()),
            roll_deg: 0.0,
            visible: true,
            locked: false,
            group_id: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct TrajectoryPath {
    pub id: String,
    pub name: String,
    pub points: Vec<[f32; 3]>,
    pub closed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_entity: Option<String>,
    pub start_frame: u32,
    pub end_frame: u32,
    pub auto_orient: bool,
    pub walk_cycle: bool,
}

impl Default for TrajectoryPath {
    fn default() -> Self {
        Self {
            id: "path-1".into(),
            name: "轨迹1".into(),
            points: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
            closed: false,
            target_entity: None,
            start_frame: 0,
            end_frame: 90,
            auto_orient: true,
            walk_cycle: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageGroup {
    pub id: String,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct OrbitCamera {
    pub target: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub distance: f32,
    pub fov_deg: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: [0.0, 0.95, 0.0],
            yaw_deg: 24.0,
            pitch_deg: 18.0,
            distance: 5.2,
            fov_deg: 48.0,
        }
    }
}

impl OrbitCamera {
    pub fn eye(self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        let pitch = self.pitch_deg.clamp(-85.0, 85.0).to_radians();
        let d = self.distance.clamp(0.4, 120.0);
        let cp = pitch.cos();
        let t = Vec3::from_array(self.target);
        t + Vec3::new(d * cp * yaw.sin(), d * pitch.sin(), d * cp * yaw.cos())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct StageScene {
    pub schema_version: u32,
    pub id: String,
    pub title: String,
    pub environment: EnvironmentSpec,
    pub calibration: CalibrationLayer,
    pub actors: Vec<ActorEntity>,
    pub props: Vec<PropEntity>,
    pub cameras: Vec<CameraEntity>,
    pub trajectories: Vec<TrajectoryPath>,
    pub timeline: StageTimeline,
    pub groups: Vec<StageGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_camera_id: Option<String>,
    pub director_view: OrbitCamera,
}

impl Default for StageScene {
    fn default() -> Self {
        let cam = CameraEntity::default();
        let active_camera_id = Some(cam.id.clone());
        Self {
            schema_version: SCENE_SCHEMA_VERSION,
            id: "stage-default".into(),
            title: "3D 导演台".into(),
            environment: EnvironmentSpec::default(),
            calibration: CalibrationLayer::default(),
            actors: vec![ActorEntity::default()],
            props: Vec::new(),
            cameras: vec![cam],
            trajectories: Vec::new(),
            timeline: StageTimeline::default(),
            groups: Vec::new(),
            active_camera_id,
            director_view: OrbitCamera::default(),
        }
    }
}

impl StageScene {
    pub fn active_camera(&self) -> Option<&CameraEntity> {
        self.active_camera_id
            .as_deref()
            .and_then(|id| self.cameras.iter().find(|c| c.id == id))
            .or_else(|| self.cameras.first())
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version == 0 || self.schema_version > SCENE_SCHEMA_VERSION {
            return Err("不支持的 3D 片场版本".into());
        }
        let total = self.actors.len() + self.props.len() + self.cameras.len();
        if total > MAX_ENTITIES {
            return Err(format!("片场对象数量超出上限（{MAX_ENTITIES}）"));
        }
        for a in &self.actors {
            if a.id.trim().is_empty() || !a.transform.valid() {
                return Err(format!("角色 {} 参数无效", a.name));
            }
        }
        for p in &self.props {
            if p.id.trim().is_empty()
                || !p.transform.valid()
                || !p
                    .dimensions
                    .iter()
                    .all(|d| d.is_finite() && (0.02..=200.0).contains(d))
            {
                return Err(format!("道具 {} 参数无效", p.name));
            }
        }
        for c in &self.cameras {
            if c.id.trim().is_empty()
                || !(12.0..=120.0).contains(&c.fov_deg)
                || !c
                    .position
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 10_000.0)
                || !c
                    .target
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 10_000.0)
            {
                return Err(format!("机位 {} 参数无效", c.name));
            }
        }
        self.timeline.validate()?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BoundRef {
    pub node_id: u64,
    pub role: String,
    pub entity_id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageSnapshot {
    pub id: String,
    pub created_at_ms: u64,
    pub scene: StageScene,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_id: Option<String>,
    pub frame_range: [u32; 2],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bound_refs: Vec<BoundRef>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StageHistoryKind {
    Photo,
    Depth,
    Video,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StageHistoryEntry {
    pub id: String,
    pub snapshot_id: String,
    pub kind: StageHistoryKind,
    /// Optional display hint for older histories. Decisions still re-read the snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_range: Option<[u32; 2]>,
    pub camera_id: String,
    pub camera_name: String,
    #[serde(with = "crate::paths")]
    #[schemars(with = "String")]
    pub file: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<u64>,
    pub prompt: String,
    pub created_at_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageModelAsset {
    pub id: String,
    pub name: String,
    #[serde(with = "crate::paths")]
    #[schemars(with = "String")]
    pub file: PathBuf,
    pub sha256: String,
    pub triangles: u32,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub has_skeleton: bool,
}
