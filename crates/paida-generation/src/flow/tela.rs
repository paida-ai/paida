//! A Tela model binds standard shot controls to a concrete H3 REST request.
//! These settings are private to the model, never part of a canvas command.
use super::*;
use crate::{Driver, ImageSizeProfile, ModelEntry, ModelModality, Profile};
use std::collections::HashSet;

mod plan;
mod wire;
pub(crate) use plan::{resolve, verify_recovery};
pub(crate) use wire::{fields, validate_cfg_options, validate_options};

pub(super) const VARIANT: &str = "tela-h3";
const VERSION: u32 = 1;
const DEFAULT_IMAGES: usize = 9;
const MAX_AV: usize = 3;
const DEFAULT_ANCHOR_BALANCED: f32 = 0.72;
const DEFAULT_ANCHOR_LOOSE: f32 = 0.45;
const DEFAULT_GUIDE_MP_BALANCED: f32 = 0.23;
pub(super) const DEFAULT_CFG_NEGATIVE_PROMPT: &str =
    "subtitles, watermark, distorted hands, extra objects, low quality";

fn default_anchor_balanced() -> f32 {
    DEFAULT_ANCHOR_BALANCED
}
fn default_anchor_loose() -> f32 {
    DEFAULT_ANCHOR_LOOSE
}
fn default_guide_mp() -> f32 {
    DEFAULT_GUIDE_MP_BALANCED
}
fn is_default_anchor_balanced(v: &f32) -> bool {
    (*v - DEFAULT_ANCHOR_BALANCED).abs() < 1e-6
}
fn is_default_anchor_loose(v: &f32) -> bool {
    (*v - DEFAULT_ANCHOR_LOOSE).abs() < 1e-6
}
fn is_default_guide_mp(v: &f32) -> bool {
    (*v - DEFAULT_GUIDE_MP_BALANCED).abs() < 1e-6
}
fn norm_f32(v: f32) -> u32 {
    if v == 0.0 {
        0.0_f32.to_bits()
    } else if v.is_nan() {
        f32::NAN.to_bits()
    } else {
        v.to_bits()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct TelaModel {
    /// The first row is the default. The exact size, not the label, goes to Tela.
    pub formats: Vec<ImageSizeProfile>,
    pub default_seconds: u32,
    pub max_input_audios: usize,
    /// False means the sound guides the new soundtrack. True locks a sole track.
    pub force_reference_audio: bool,
    pub generate_audio: bool,
    /// Optional negative guidance CFG; None or <= 1.0 disables CFG (keeps 12.10 speed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cfg: Option<f32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_negative_prompt: String,
    /// `keyframe_until` for `AnchorStrength::Balanced` (default 0.72, range 0.1..=1.0).
    #[serde(
        default = "default_anchor_balanced",
        skip_serializing_if = "is_default_anchor_balanced"
    )]
    pub anchor_balanced_until: f32,
    /// `keyframe_until` for `AnchorStrength::Loose` (default 0.45, range 0.1..=1.0).
    #[serde(
        default = "default_anchor_loose",
        skip_serializing_if = "is_default_anchor_loose"
    )]
    pub anchor_loose_until: f32,
    /// Reference video megapixel budget for `MotionGuidance::Balanced`/`SemanticOnly` (default 0.23, range 0.08..=2.0).
    #[serde(
        default = "default_guide_mp",
        skip_serializing_if = "is_default_guide_mp"
    )]
    pub guide_megapixels_balanced: f32,
}

impl PartialEq for TelaModel {
    fn eq(&self, other: &Self) -> bool {
        self.formats == other.formats
            && self.default_seconds == other.default_seconds
            && self.max_input_audios == other.max_input_audios
            && self.force_reference_audio == other.force_reference_audio
            && self.generate_audio == other.generate_audio
            && self.cfg.map(norm_f32) == other.cfg.map(norm_f32)
            && self.default_negative_prompt == other.default_negative_prompt
            && norm_f32(self.anchor_balanced_until) == norm_f32(other.anchor_balanced_until)
            && norm_f32(self.anchor_loose_until) == norm_f32(other.anchor_loose_until)
            && norm_f32(self.guide_megapixels_balanced)
                == norm_f32(other.guide_megapixels_balanced)
    }
}

impl Eq for TelaModel {}

impl Default for TelaModel {
    fn default() -> Self {
        let mut formats = Vec::new();
        for short in [384, 448, 480, 576, 720, 1080] {
            for (x, y) in [(16, 9), (9, 16), (1, 1), (4, 3), (3, 4), (21, 9), (5, 3)] {
                let pixels = |n: u32| {
                    let step = 32 * x.min(y);
                    ((short * n + step / 2) / step) * 32
                };
                formats.push(ImageSizeProfile {
                    ratio: format!("{x}:{y}"),
                    resolution: format!("{short}P"),
                    dimensions: Dimensions {
                        width: pixels(x),
                        height: pixels(y),
                    },
                });
            }
        }
        Self {
            formats,
            default_seconds: 2,
            max_input_audios: MAX_AV,
            force_reference_audio: false,
            generate_audio: true,
            cfg: None,
            default_negative_prompt: String::new(),
            anchor_balanced_until: DEFAULT_ANCHOR_BALANCED,
            anchor_loose_until: DEFAULT_ANCHOR_LOOSE,
            guide_megapixels_balanced: DEFAULT_GUIDE_MP_BALANCED,
        }
    }
}

impl TelaModel {
    pub const FPS: u32 = 24;

    pub fn cfg_active(&self) -> bool {
        self.cfg.is_some_and(|v| v.is_finite() && v > 1.0)
    }

    pub fn frames(seconds: u32) -> u32 {
        super::plan::h3_frames(seconds.min(600), Self::FPS)
    }

    pub(crate) fn validate(&self, entry: &ModelEntry) -> Result<()> {
        use Capability::*;
        if !entry.modality.is_picture()
            || !entry.capabilities.iter().all(|cap| {
                matches!(
                    cap,
                    Image | Video | ImageToVideo | FirstLastFrame | ReferenceToVideo
                )
            })
        {
            return Err("Tela H3 仅接受文生图、文生视频、首帧、首尾帧和全能参考".into());
        }
        if self.formats.is_empty() || self.formats.len() > 128 {
            return Err("请为 Tela 模型配置 1 至 128 组画幅与分辨率".into());
        }
        let mut names = HashSet::new();
        for f in &self.formats {
            if !params::safe_text(&f.ratio, 32)
                || !params::safe_text(&f.resolution, 64)
                || !names.insert((f.ratio.as_str(), f.resolution.as_str()))
            {
                return Err("画幅与分辨率需填写有效名称，同一个组合只能映射一种尺寸".into());
            }
            let d = f.dimensions.checked()?;
            if d.width % 32 != 0 || d.height % 32 != 0 {
                return Err(format!(
                    "{} · {} 的宽高必须是 32 的倍数",
                    f.ratio, f.resolution
                ));
            }
        }
        if self.max_input_audios > MAX_AV || entry.max_input_videos.is_some_and(|v| v > MAX_AV) {
            return Err("全能参考的视频和音频上限各为 3 段".into());
        }
        if let Some(cfg) = self.cfg
            && (!cfg.is_finite() || !(0.0..=20.0).contains(&cfg))
        {
            return Err("Tela 负向引导 CFG 需为 0.0 至 20.0 之间的有限数值".into());
        }
        validate_negative_prompt(Some(&self.default_negative_prompt))?;
        if !self.anchor_balanced_until.is_finite()
            || !(0.1..=1.0).contains(&self.anchor_balanced_until)
            || !self.anchor_loose_until.is_finite()
            || !(0.1..=1.0).contains(&self.anchor_loose_until)
        {
            return Err("Tela 起收幅保护阈值需在 0.1 至 1.0 之间".into());
        }
        if !self.guide_megapixels_balanced.is_finite()
            || !(0.08..=2.0).contains(&self.guide_megapixels_balanced)
        {
            return Err("Tela 动作视频参考像素上限需在 0.08 至 2.0 MP 之间".into());
        }
        if entry.supports_video() {
            if !(1..=600).contains(&self.default_seconds)
                || (!entry.durations.is_empty() && !entry.durations.contains(&self.default_seconds))
                || entry.durations.iter().collect::<HashSet<_>>().len() != entry.durations.len()
            {
                return Err("请核对可选时长，默认秒数应在可选列表内且时长不能重复".into());
            }
            if entry.audio_control == AudioControl::Unknown {
                return Err("请在 Tela 模型中指定视频声音是可切换、开启或关闭".into());
            }
        }
        Ok(())
    }

    fn audio(&self, model: &ModelEntry, cap: Capability) -> AudioControl {
        if cap.video() {
            model.audio_control
        } else {
            AudioControl::Unsupported
        }
    }

    pub(crate) fn limits(&self, profile: &Profile, model: &ModelEntry) -> [usize; 3] {
        [
            model
                .max_input_images
                .unwrap_or(DEFAULT_IMAGES)
                .min(profile.max_references.unwrap_or(16)),
            model.max_input_videos.unwrap_or(MAX_AV).min(MAX_AV),
            self.max_input_audios
                .min(if model.audio_control == AudioControl::Unsupported {
                    0
                } else if self.force_reference_audio {
                    1
                } else {
                    MAX_AV
                }),
        ]
    }

    pub(crate) fn viable(&self, p: &Profile, m: &ModelEntry, cap: Capability) -> bool {
        let [images, videos, audios] = self.limits(p, m);
        match cap {
            Capability::Image | Capability::Video => true,
            Capability::ImageToVideo => images >= 1,
            Capability::FirstLastFrame => images >= 2,
            Capability::ReferenceToVideo => images + videos + audios > 0,
            _ => false,
        }
    }

    pub(crate) fn advertised(&self, p: &Profile, m: &ModelEntry, cap: Capability) -> bool {
        if !self.viable(p, m, cap) || self.formats.is_empty() {
            return false;
        }
        // The usual case has no second catalogue restrictions. Avoid allocating
        // formats and controls for every frame of the canvas model picker.
        if m.aspect_ratios.is_empty()
            && m.resolutions.is_empty()
            && (if cap.video() {
                m.video_profiles.is_empty()
            } else {
                m.image_profiles.is_empty()
            })
        {
            return true;
        }
        self.spec(p, m, cap).is_ok()
    }

    pub(crate) fn limit_for(
        &self,
        p: &Profile,
        m: &ModelEntry,
        cap: Capability,
        kind: SlotKind,
    ) -> usize {
        self.slots(p, m, cap)
            .iter()
            .filter(|slot| slot.kind == kind)
            .count()
    }

    fn slots(&self, p: &Profile, m: &ModelEntry, cap: Capability) -> Vec<CreationSlot> {
        use SlotKind::*;
        let [images, videos, audios] = self.limits(p, m);
        let mut slots = Vec::new();
        let mut add = |kind, required| slots.push(CreationSlot { kind, required });
        match cap {
            Capability::ImageToVideo => add(First, true),
            Capability::FirstLastFrame => {
                add(First, true);
                add(Last, true);
            }
            Capability::ReferenceToVideo => {
                for (kind, n) in [(Image, images), (Video, videos), (Audio, audios)] {
                    for _ in 0..n {
                        add(kind, false);
                    }
                }
            }
            _ => {}
        }
        slots
    }
}

impl ModelEntry {
    /// Explicit user action. Catalogues only opt in via a declared H3 family.
    pub fn enable_tela_h3(&mut self) {
        let mut entry = Self::new(self.id.clone(), ModelModality::Video);
        entry.label = self.label.clone();
        entry.enabled = self.enabled;
        entry.source = self.source;
        entry.unlisted = self.unlisted;
        entry.capabilities = vec![
            Capability::Image,
            Capability::Video,
            Capability::ImageToVideo,
            Capability::FirstLastFrame,
            Capability::ReferenceToVideo,
        ];
        entry.audio_control = AudioControl::Toggle;
        entry.max_input_images = Some(DEFAULT_IMAGES);
        entry.max_input_videos = Some(MAX_AV);
        entry.durations = (1..=15).collect();
        entry.tela = Some(TelaModel::default());
        *self = entry;
    }
}

/// Only the Tela connector can interpret a declared family. A file name,
/// display label or a third-party service's "owned_by" never selects it.
pub(crate) fn from_catalogue(entry: &mut ModelEntry, item: &Value) {
    if item.get("family").and_then(Value::as_str) != Some("h3")
        || !entry.supports_video()
        || item
            .get("default_fps")
            .is_some_and(|v| v.as_f64() != Some(f64::from(TelaModel::FPS)))
        || entry
            .capabilities
            .iter()
            .any(|c| !c.video() && *c != Capability::Image)
    {
        return;
    }
    let mut mapped = entry.clone();
    mapped.tela = Some(TelaModel::default());
    mapped.max_input_images = Some(entry.max_input_images.unwrap_or(DEFAULT_IMAGES));
    mapped.max_input_videos = Some(entry.max_input_videos.unwrap_or(MAX_AV).min(MAX_AV));
    mapped.durations = (1..=15).collect();
    mapped.audio_control = match entry.audio_control {
        AudioControl::Unsupported | AudioControl::Unknown => AudioControl::Unsupported,
        _ => AudioControl::Toggle,
    };
    if mapped.validate().is_ok() {
        *entry = mapped;
    }
}

impl Profile {
    /// Validate a draft before replacing its saved entry. This never checks
    /// credentials, makes a network request or requires the model to be saved.
    pub fn check_tela_options(&self, entry: &ModelEntry) -> Result<()> {
        let Some(mapping) = &entry.tela else {
            return Ok(());
        };
        if self.driver != Driver::Tela {
            return Err("Tela 模型参数只能用于 Tela 连接".into());
        }
        entry.validate()?;
        validate_options(self)?;
        if mapping.cfg_active() {
            validate_cfg_options(self)?;
        }
        if !entry.enabled {
            return Ok(());
        }
        let mut any = false;
        let mut problem = None;
        for &cap in &entry.capabilities {
            if mapping.viable(self, entry, cap) {
                match mapping.spec(self, entry, cap) {
                    Ok(_) => any = true,
                    Err(message) => problem = Some(message),
                }
            }
        }
        if any {
            Ok(())
        } else {
            Err(problem.unwrap_or_else(|| {
                "当前参考上限与已选模型能力不符，请检查图片、视频和音频数量".into()
            }))
        }
    }

    pub(crate) fn tela_model(&self, id: &str) -> Option<(&ModelEntry, &TelaModel)> {
        if self.driver != Driver::Tela {
            return None;
        }
        let model = self.models.iter().find(|m| m.id == id)?;
        Some((model, model.tela.as_ref()?))
    }
}
