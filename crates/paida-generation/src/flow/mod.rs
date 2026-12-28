//! Versioned ComfyUI workflows live in the trusted device catalogue.
//! A shot selects a model, a mode and standard output controls. Only the
//! backend resolves the matching graph and pins its release for recovery.
use crate::{AudioControl, Capability, Dimensions, Result, Workflow, sha256_hex};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;

mod analysis;
mod compile;
mod controls;
mod creation;
mod dependencies;
mod graph;
mod h3;
mod import;
mod media;
mod options;
mod params;
mod plan;
mod run;
mod selflift;
pub(crate) mod tela;
mod validate;

pub use controls::{
    AnchorStrength, LipSyncWindow, MAX_LIP_SYNC_WINDOW_MS, MAX_NEGATIVE_PROMPT_BYTES,
    MotionGuidance, PerformanceMode, RefImageRole, validate_lip_sync_window,
    validate_negative_prompt,
};
pub use creation::{CreationSlot, CreationSpec, editable_scalar_target};
pub use dependencies::{check_dependencies, check_dependency_catalogue};
pub use h3::resolution_selector_dimensions;
pub use media::{validate_reference_audio, validate_reference_image, validate_reference_video};
pub use params::protected_input;
pub use plan::{resolve_plan, select_workflow};
pub(crate) use run::{build_prompt, output_id, recovery_output};
pub(crate) use validate::validate_catalogue;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct WorkflowSelection {
    #[serde(deserialize_with = "params::read_variant")]
    pub variant_id: String,
    pub version: u32,
    /// Read old journal entries without replaying their overrides.
    /// New jobs always use the trusted model's internal defaults.
    #[serde(deserialize_with = "params::read_overrides")]
    #[schemars(schema_with = "params::override_schema")]
    pub overrides: BTreeMap<String, Value>,
}

impl fmt::Debug for WorkflowSelection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkflowSelection")
            .field("version", &self.version)
            .field("override_count", &self.overrides.len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    #[default]
    Fixed,
    More,
    Common,
}
impl Placement {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fixed => "固定",
            Self::More => "更多",
            Self::Common => "常用",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Timing {
    #[default]
    Fixed,
    H3,
    Seconds,
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    #[default]
    Image,
    Video,
    Audio,
    First,
    Last,
    Mask,
}
impl SlotKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "参考图",
            Self::Video => "参考视频",
            Self::Audio => "参考音频",
            Self::First => "首帧",
            Self::Last => "尾帧",
            Self::Mask => "蒙版",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowSlot {
    pub kind: SlotKind,
    pub target: String,
    #[serde(default = "required")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub optional_inputs: Vec<String>,
}
const fn required() -> bool {
    true
}
impl Default for WorkflowSlot {
    fn default() -> Self {
        Self {
            kind: SlotKind::Image,
            target: String::new(),
            required: true,
            optional_inputs: vec![],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkflowParameter {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub placement: Placement,
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkflowFormat {
    pub ratio: String,
    pub resolution: String,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub megapixels: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio_label: Option<String>,
}
impl WorkflowFormat {
    pub fn dimensions(&self) -> Dimensions {
        Dimensions {
            width: self.width,
            height: self.height,
        }
    }
}

/// Intentionally excludes the untrusted canvas, sample prompts, paths and previews.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct WorkflowAnalysis {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source_fingerprint: String,
    pub nodes: usize,
    pub links: usize,
    pub groups: usize,
    pub output_node: Option<String>,
    pub hints: Vec<String>,
    pub warnings: Vec<String>,
    pub required_classes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub weight_hints: Vec<WeightHint>,
    pub sources: Vec<WorkflowSlot>,
}

/// Candidate weight read from a known loader on an editor canvas. Compare
/// digests locally, retaining neither the source path nor its file name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeightHint {
    pub node: String,
    pub class_type: String,
    pub input: String,
    pub name_digest: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowPreset {
    pub model_id: String,
    pub variant_id: String,
    pub label: String,
    #[serde(default = "one")]
    pub version: u32,
    pub capability: Capability,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub default: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<Workflow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis: Option<WorkflowAnalysis>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<WorkflowParameter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<WorkflowSlot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formats: Vec<WorkflowFormat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub durations: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<Dimensions>,
    #[serde(default)]
    pub timing: Timing,
    #[serde(default)]
    pub audio: AudioControl,
}
const fn one() -> u32 {
    1
}

impl fmt::Debug for WorkflowPreset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkflowPreset")
            .field("variant_id", &self.variant_id)
            .field("version", &self.version)
            .field("capability", &self.capability)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl Default for WorkflowPreset {
    fn default() -> Self {
        Self::new("", Capability::Image)
    }
}

impl WorkflowPreset {
    pub fn new(model_id: &str, capability: Capability) -> Self {
        Self {
            model_id: model_id.to_string(),
            variant_id: crate::settings::nonce().unwrap_or_else(|_| "workflow".into()),
            label: capability.label().into(),
            version: 1,
            capability,
            enabled: false,
            default: false,
            workflow: None,
            analysis: None,
            parameters: Vec::new(),
            slots: Vec::new(),
            formats: Vec::new(),
            durations: Vec::new(),
            fps: None,
            frames: None,
            dimensions: None,
            timing: Timing::Fixed,
            audio: AudioControl::Unknown,
        }
    }

    /// Fast render-path check. Detailed validation happens on save and dispatch.
    pub fn ready(&self) -> bool {
        self.enabled && self.workflow.is_some()
    }

    pub fn next_version(&self) -> Self {
        let mut next = self.clone();
        next.version = self.version.saturating_add(1);
        next
    }

    pub fn selection(&self) -> WorkflowSelection {
        WorkflowSelection {
            variant_id: self.variant_id.clone(),
            version: self.version,
            overrides: BTreeMap::new(),
        }
    }

    pub fn slot_limit(&self, kind: SlotKind) -> usize {
        self.declared_slots()
            .iter()
            .filter(|s| s.kind == kind)
            .count()
    }

    fn declared_slots(&self) -> std::borrow::Cow<'_, [WorkflowSlot]> {
        use std::borrow::Cow;
        if self.slots.is_empty()
            && self.capability.reference()
            && let Some(wf) = &self.workflow
            && let Ok(mut map) = graph::targets(&wf.graph, wf)
            && let Ok(slots) = graph::legacy_slots(&mut map)
        {
            return Cow::Owned(slots);
        }
        Cow::Borrowed(&self.slots)
    }

    pub fn parameter(&self, key: &str) -> Option<&WorkflowParameter> {
        self.parameters.iter().find(|p| p.key == key)
    }

    pub fn display_label(&self) -> &str {
        self.capability.display_workflow_label(&self.label)
    }

    pub fn summary(&self) -> String {
        let title = self.display_label();
        let purpose = self.capability.label();
        let detail = if title == purpose {
            String::new()
        } else {
            format!(" · {purpose}")
        };
        format!(
            "{title} · v{}{detail} · {}",
            self.version,
            if self.ready() {
                "已启用"
            } else if self.workflow.is_none() {
                "待配对 API 图"
            } else {
                "未启用"
            }
        )
    }

    /// Fingerprint pins the executable settings, independent of lifecycle flags.
    pub fn fingerprint(&self) -> String {
        let mut copy = self.clone();
        if copy.workflow.is_some() {
            copy.analysis = None;
        }
        copy.default = false;
        copy.enabled = false;
        sha256_hex(&serde_json::to_vec(&copy).unwrap_or_default())
    }
}

/// What the selected model will do with the separate audio input. Resolved
/// output metadata only. A shot never submits this value to select a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceAudioUse {
    Guide,
    Soundtrack,
}

fn is_default_performance_mode(mode: &Option<PerformanceMode>) -> bool {
    matches!(mode, None | Some(PerformanceMode::Auto))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkflowPlan {
    pub selection: WorkflowSelection,
    pub label: String,
    pub model_id: String,
    pub capability: Capability,
    pub dimensions: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub frames: Option<u32>,
    pub fps: Option<u32>,
    pub resolution: Option<String>,
    pub aspect_ratio: Option<String>,
    pub generate_audio: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_audio_use: Option<ReferenceAudioUse>,
    #[serde(default, skip_serializing_if = "is_default_performance_mode")]
    pub performance_mode: Option<PerformanceMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lip_sync_window: Option<LipSyncWindow>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub anchored_reference: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_strength: Option<AnchorStrength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_guidance: Option<MotionGuidance>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub negative_prompt_active: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cfg_active: bool,
    pub seed: Option<u32>,
    pub seed_fixed: bool,
    /// A provider may reserve zero for "random" even for reproducible shots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_min: Option<u32>,
    pub fingerprint: String,
    #[serde(deserialize_with = "params::read_overrides")]
    pub values: BTreeMap<String, Value>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "params::read_labels"
    )]
    pub labels: BTreeMap<String, String>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "params::read_defaults"
    )]
    pub defaults: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkflowChange {
    pub key: String,
    pub label: String,
    pub default: Value,
    pub actual: Value,
}

impl WorkflowPlan {
    /// Include a subsequently frozen seed in the comparison without
    /// deserializing the graph or re-reading device settings.
    pub fn changes(&self) -> Vec<WorkflowChange> {
        self.defaults
            .iter()
            .filter_map(|(key, default)| {
                let actual = match key.as_str() {
                    "seed" => Value::from(self.seed?),
                    "resolution" => Value::from(self.resolution.as_deref()?),
                    "aspect_ratio" => Value::from(self.aspect_ratio.as_deref()?),
                    "generate_audio" => Value::from(self.generate_audio?),
                    "seconds" => Value::from(self.seconds?),
                    _ => self.values.get(key)?.clone(),
                };
                (actual != *default).then(|| WorkflowChange {
                    key: key.clone(),
                    label: self.labels.get(key).unwrap_or(key).clone(),
                    default: default.clone(),
                    actual,
                })
            })
            .collect()
    }

    pub fn summary(&self) -> String {
        let mut items = vec![self.model_id.clone()];
        if let Some(d) = self.dimensions {
            items.push(format!("{} × {}", d.width, d.height));
        }
        if let (Some(frames), Some(fps)) = (self.frames, self.fps.filter(|v| *v > 0)) {
            items.push(format!(
                "{frames} 帧 / {fps} fps · 约 {:.3} 秒",
                frames as f64 / fps as f64
            ));
        } else if let Some(d) = self.seconds {
            items.push(format!("{d} 秒"));
        }
        if let Some(audio) = self.generate_audio {
            items.push(if audio { "含音频" } else { "无音频" }.into());
        }
        items.join(" · ")
    }
    pub fn resolve_seed(&self, requested: Option<u32>) -> Result<Option<u32>> {
        if requested
            .zip(self.seed_min)
            .is_some_and(|(seed, min)| seed < min)
        {
            return Err("该模型会将种子 0 改为随机值，请留空或选择非零种子".into());
        }
        if self.seed_fixed && requested.is_some() && requested != self.seed {
            return Err("所选模型不支持指定此种子，请重新预检".into());
        }
        Ok(requested.or(self.seed))
    }
}

/// v1 keys stay byte-for-byte unchanged for all legacy callers.
pub fn workflow_idempotency_key(
    base: &str,
    plan: Option<&WorkflowPlan>,
    videos: &[Vec<u8>],
    audios: &[Vec<u8>],
) -> String {
    if plan.is_none() && videos.is_empty() && audios.is_empty() {
        return base.into();
    }
    let mut bytes = b"paida-typed-workflow-v1".to_vec();
    bytes.extend_from_slice(base.as_bytes());
    bytes.extend_from_slice(&serde_json::to_vec(&plan).unwrap_or_default());
    for group in [videos, audios] {
        bytes.extend_from_slice(&(group.len() as u64).to_be_bytes());
        for media in group {
            bytes.extend_from_slice(sha256_hex(media).as_bytes());
        }
    }
    sha256_hex(&bytes)
}

/// Preserves v1 hashes byte-for-byte when all Studio 12.11 consistency fields
/// and plan flags are unset/default; otherwise mixes domain tag
/// `paida-consistency-v2`, anchor frame digests, and control semantics.
#[allow(clippy::too_many_arguments)]
pub fn workflow_idempotency_key_v2(
    base: &str,
    plan: Option<&WorkflowPlan>,
    videos: &[Vec<u8>],
    audios: &[Vec<u8>],
    first_frame: Option<&[u8]>,
    last_frame: Option<&[u8]>,
    negative_prompt: Option<&str>,
    anchor_strength: Option<AnchorStrength>,
    motion_guidance: Option<MotionGuidance>,
    image_roles: &[RefImageRole],
) -> String {
    let neg = negative_prompt.map(str::trim).filter(|s| !s.is_empty());
    let plan_has_v2 = plan.is_some_and(|p| {
        p.anchored_reference
            || p.anchor_strength.is_some()
            || p.motion_guidance.is_some()
            || p.negative_prompt_active
            || p.cfg_active
    });
    let has_v2 = plan_has_v2
        || first_frame.is_some()
        || neg.is_some()
        || anchor_strength.is_some()
        || motion_guidance.is_some()
        || !image_roles.is_empty();
    if !has_v2 {
        return workflow_idempotency_key(base, plan, videos, audios);
    }
    let v1 = workflow_idempotency_key(base, plan, videos, audios);
    let mut bytes = b"paida-consistency-v2".to_vec();
    bytes.extend_from_slice(&(v1.len() as u64).to_be_bytes());
    bytes.extend_from_slice(v1.as_bytes());
    for frame in [first_frame, last_frame] {
        match frame {
            Some(raw) => {
                bytes.push(1);
                bytes.extend_from_slice(sha256_hex(raw).as_bytes());
            }
            None => bytes.push(0),
        }
    }
    match neg {
        Some(text) => {
            bytes.push(1);
            bytes.extend_from_slice(&(text.len() as u64).to_be_bytes());
            bytes.extend_from_slice(text.as_bytes());
        }
        None => bytes.push(0),
    }
    bytes.push(match anchor_strength {
        None => 0,
        Some(AnchorStrength::Strict) => 1,
        Some(AnchorStrength::Balanced) => 2,
        Some(AnchorStrength::Loose) => 3,
    });
    bytes.push(match motion_guidance {
        None => 0,
        Some(MotionGuidance::Balanced) => 1,
        Some(MotionGuidance::SemanticOnly) => 2,
        Some(MotionGuidance::Full) => 3,
    });
    bytes.extend_from_slice(&(image_roles.len() as u64).to_be_bytes());
    for role in image_roles {
        bytes.push(match role {
            RefImageRole::General => 0,
            RefImageRole::Character => 1,
            RefImageRole::Scene => 2,
            RefImageRole::Prop => 3,
        });
    }
    sha256_hex(&bytes)
}

/// Preserves v2/v1 hashes byte-for-byte when dialogue performance mode is
/// unset/`Auto` and no lip-sync window is set (in both inputs and plan);
/// otherwise mixes domain tag `paida-dialogue-v3`, mode, and window bounds.
#[allow(clippy::too_many_arguments)]
pub fn workflow_idempotency_key_v3(
    base: &str,
    plan: Option<&WorkflowPlan>,
    videos: &[Vec<u8>],
    audios: &[Vec<u8>],
    first_frame: Option<&[u8]>,
    last_frame: Option<&[u8]>,
    negative_prompt: Option<&str>,
    anchor_strength: Option<AnchorStrength>,
    motion_guidance: Option<MotionGuidance>,
    image_roles: &[RefImageRole],
    performance_mode: Option<PerformanceMode>,
    lip_sync_window: Option<LipSyncWindow>,
) -> String {
    let mode = performance_mode
        .filter(|m| !m.is_default())
        .or_else(|| plan.and_then(|p| p.performance_mode.filter(|m| !m.is_default())));
    let window = lip_sync_window.or_else(|| plan.and_then(|p| p.lip_sync_window));
    let v2 = workflow_idempotency_key_v2(
        base,
        plan,
        videos,
        audios,
        first_frame,
        last_frame,
        negative_prompt,
        anchor_strength,
        motion_guidance,
        image_roles,
    );
    if mode.is_none() && window.is_none() {
        return v2;
    }
    let mut bytes = b"paida-dialogue-v3".to_vec();
    bytes.extend_from_slice(&(v2.len() as u64).to_be_bytes());
    bytes.extend_from_slice(v2.as_bytes());
    bytes.push(match mode {
        None | Some(PerformanceMode::Auto) => 0,
        Some(PerformanceMode::LipSync) => 1,
        Some(PerformanceMode::VoiceGuide) => 2,
        Some(PerformanceMode::SilentListen) => 3,
        Some(PerformanceMode::AmbientOnly) => 4,
    });
    match window {
        Some(w) => {
            bytes.push(1);
            bytes.extend_from_slice(&w.start_ms.to_be_bytes());
            bytes.extend_from_slice(&w.end_ms.to_be_bytes());
        }
        None => bytes.push(0),
    }
    sha256_hex(&bytes)
}
