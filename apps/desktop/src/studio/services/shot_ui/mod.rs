//! One set of shot controls across standalone creation, canvas and director.
//! Editors keep *only* explicit shot overrides. Model defaults are read at
//! display and preparation time and never materialized in the editable draft.
mod controls;
mod wire;
pub(in crate::studio) use controls::panel;
pub(in crate::studio::services) use wire::wire_sheet;

use super::MediaTuple;
use paida_core::render::VideoMode;
use paida_generation::{
    AudioControl, Capability, CreationSpec, Placement, Profile, SlotKind, WorkflowPlan,
};

pub(in crate::studio) use paida_core::render::ShotParameters;

pub(in crate::studio) fn parameters(tuple: MediaTuple, seed: Option<u32>) -> ShotParameters {
    ShotParameters {
        aspect_ratio: tuple.aspect_ratio,
        resolution: tuple.resolution,
        seconds: tuple.seconds,
        generate_audio: tuple.generate_audio,
        seed,
    }
}

pub(in crate::studio) fn tuple(values: &ShotParameters) -> MediaTuple {
    MediaTuple {
        aspect_ratio: values.aspect_ratio.clone(),
        resolution: values.resolution.clone(),
        seconds: values.seconds,
        generate_audio: values.generate_audio,
    }
}

#[derive(Clone, Copy, Default)]
pub(in crate::studio) struct Counts {
    pub images: usize,
    pub videos: usize,
    pub audios: usize,
}

impl Counts {
    pub fn spec(self, p: &Profile, model: &str, cap: Capability) -> Option<CreationSpec> {
        // A pair-only model still has a useful editor after selecting its
        // first anchor. Only the display contract anticipates the missing
        // tail. Validation and dispatch always use the actual media.
        let images = if cap == Capability::FirstLastFrame && self.images == 1 {
            2
        } else {
            self.images
        };
        p.creation_spec_for_inputs(model, cap, images, self.videos, self.audios)
            .ok()
            .flatten()
    }
}

pub(in crate::studio) fn typed(p: &Profile, model: &str) -> bool {
    p.has_model_routes(model)
}

/// A mode selects semantic roles even before its required slots are filled.
pub(in crate::studio) fn editing_capability(
    p: &Profile,
    model: &str,
    mode: Option<VideoMode>,
    requested: Capability,
) -> Capability {
    use Capability::*;
    let has = |cap| p.supports_model_route(model, cap);
    let Some(mode) = mode else {
        return if requested == Image && !has(Image) && has(Edit) {
            Edit
        } else {
            requested
        };
    };
    match mode {
        VideoMode::FirstLastFrame if requested == FirstLastFrame || !has(ImageToVideo) => {
            FirstLastFrame
        }
        VideoMode::FirstLastFrame => ImageToVideo,
        VideoMode::Reference if requested == Video && has(Video) => Video,
        VideoMode::Reference => ReferenceToVideo,
    }
}

pub(in crate::studio) fn mode_available(p: &Profile, model: &str, mode: VideoMode) -> bool {
    let allows = |cap| {
        if typed(p, model) {
            p.supports_model_route(model, cap)
        } else {
            p.find_model_for(model, cap).is_some()
        }
    };
    match mode {
        VideoMode::FirstLastFrame => {
            allows(Capability::ImageToVideo) || allows(Capability::FirstLastFrame)
        }
        VideoMode::Reference => {
            allows(Capability::ReferenceToVideo)
                || allows(Capability::Video)
                || (!typed(p, model) && allows(Capability::ImageToVideo))
        }
    }
}

pub(in crate::studio) fn editable(spec: &CreationSpec, key: &str) -> bool {
    spec.parameter(key)
        .is_none_or(|p| p.placement != Placement::Fixed)
}

/// Only freeze a random seed. If the catalogue specifies a number, let
/// the generation service resolve that number. Never pin it in the draft.
pub(in crate::studio::services) fn local_seed(
    values: &ShotParameters,
    spec: &CreationSpec,
    frozen: u32,
) -> Option<u32> {
    let random = spec.seed_bound
        && spec
            .parameter("seed")
            .is_none_or(|p| !p.default.is_number());
    values.seed.or_else(|| random.then_some(frozen))
}

/// Retain previous edits when settings change. Offer an explicit repair
/// in place of silently substituting an incompatible model default.
fn conflict(t: &ShotParameters, spec: &CreationSpec) -> Option<&'static str> {
    if (t.aspect_ratio.is_some() || t.resolution.is_some())
        && spec
            .choose_format(t.aspect_ratio.as_deref(), t.resolution.as_deref())
            .is_none()
    {
        return Some("原画幅或分辨率不适用于当前模型");
    }
    if let Some(seconds) = t.seconds
        && !(spec.durations.contains(&seconds)
            || spec.durations.is_empty() && spec.seconds_default() == Some(seconds))
    {
        return Some("原时长不适用于当前模型");
    }
    if let Some(on) = t.generate_audio
        && (spec.audio != AudioControl::Toggle || !editable(spec, "generate_audio"))
        && effective(&ShotParameters::default(), spec).generate_audio != Some(on)
    {
        return Some("原成片声音设置不适用于当前模型");
    }
    if let Some(seed) = t.seed
        && (!spec.seed_bound
            || spec.parameter("seed").is_some_and(|p| {
                p.placement == Placement::Fixed
                    && p.default.as_u64().is_some_and(|v| v != u64::from(seed))
            }))
    {
        return Some("原复拍参数不适用于当前模型");
    }
    None
}

/// Use exactly the provider's choice for partially specified formats.
/// In particular an edited ratio must not freeze the resolution or vice versa.
pub(in crate::studio) fn effective(values: &ShotParameters, spec: &CreationSpec) -> MediaTuple {
    let mut tuple = tuple(values);
    if let Some(f) = spec.choose_format(tuple.aspect_ratio.as_deref(), tuple.resolution.as_deref())
    {
        tuple.aspect_ratio = Some(f.ratio.clone());
        tuple.resolution = Some(f.resolution.clone());
    }
    tuple.seconds = tuple.seconds.or_else(|| spec.seconds_default());
    if tuple.generate_audio.is_none() {
        tuple.generate_audio = match spec.audio {
            AudioControl::AlwaysOn => Some(true),
            AudioControl::Unsupported => Some(false),
            AudioControl::Unknown => None,
            AudioControl::Toggle => spec
                .parameter("generate_audio")
                .and_then(|p| p.default.as_bool()),
        };
    }
    tuple
}

pub(in crate::studio) fn compact(values: &ShotParameters, spec: &CreationSpec) -> String {
    if conflict(values, spec).is_some() {
        return "请核对镜头参数".into();
    }
    let t = effective(values, spec);
    let mut parts = Vec::new();
    if let Some(r) = t.aspect_ratio {
        parts.push(r);
    }
    if let Some(r) = t.resolution {
        parts.push(r);
    }
    if parts.is_empty()
        && let Some(d) = spec.dimensions
    {
        parts.push(format!("{}×{}", d.width, d.height));
    }
    if let Some(s) = t.seconds {
        parts.push(format!("{s}s"));
    } else if let (Some(n), Some(fps)) = (spec.frames, spec.fps)
        && fps > 0
    {
        parts.push(format!("{:.2}s", n as f64 / fps as f64));
    }
    if parts.is_empty() {
        "镜头参数".into()
    } else {
        parts.join(" · ")
    }
}

pub(in crate::studio) fn audio_label(spec: &CreationSpec, active: Option<bool>) -> &'static str {
    match spec.audio {
        AudioControl::Toggle if active == Some(true) => "成片有声",
        AudioControl::Toggle if active.is_none() => "声音随模型",
        AudioControl::Toggle | AudioControl::Unsupported => "成片静音",
        AudioControl::AlwaysOn => "固定有声",
        AudioControl::Unknown => "声音随模型",
    }
}

fn limits(spec: &CreationSpec) -> String {
    let mut kinds = Vec::new();
    for (k, label) in [
        (SlotKind::First, "首帧"),
        (SlotKind::Last, "尾帧"),
        (SlotKind::Image, "图片"),
        (SlotKind::Video, "视频"),
        (SlotKind::Audio, "音频"),
    ] {
        let n = spec.slot_limit(k);
        let min = spec.slot_min(k);
        if n > 0 {
            kinds.push(if min == n {
                format!("{label} × {n}")
            } else if min == 0 {
                format!("{label} ≤ {n}")
            } else {
                format!("{label} {min}–{n}")
            });
        }
    }
    if kinds.is_empty() {
        "只接收文字提示".into()
    } else {
        kinds.join("  ·  ")
    }
}

/// Never render raw provider metadata on a consent sheet. Include the effective
/// format and actual duration, which may be rounded up to whole frame groups.
pub(in crate::studio) fn plan_lines(plan: &WorkflowPlan) -> Vec<String> {
    let mut lines = Vec::new();
    let mut output = Vec::new();
    if let Some(ratio) = &plan.aspect_ratio {
        output.push(ratio.clone());
    }
    if let Some(res) = &plan.resolution {
        output.push(res.clone());
    }
    if let Some(d) = plan.dimensions {
        output.push(format!("{} × {}", d.width, d.height));
    }
    if !output.is_empty() {
        lines.push(output.join("  ·  "));
    }
    if let (Some(frames), Some(fps)) = (plan.frames, plan.fps)
        && fps > 0
    {
        let actual = frames as f64 / fps as f64;
        lines.push(format!("{frames} 帧 · {fps} fps · 实际 {actual:.2} 秒"));
    } else if let Some(n) = plan.seconds {
        lines.push(format!("{n} 秒"));
    }
    if let Some(on) = plan.generate_audio {
        lines.push(format!("成片音轨{}", if on { "开启" } else { "关闭" }));
    }
    lines
}

/// Keep only a local digest on the consent page. Neither the serialized graph
/// nor the provider's connection details belong in the approval metadata.
pub(in crate::studio::services) fn profile_digest(profile: &Profile) -> Result<String, String> {
    let bytes = serde_json::to_vec(profile).map_err(|_| "无法核对服务配置")?;
    Ok(paida_generation::sha256_hex(&bytes))
}

/// Red pills preserve the original stable marker after an unlink. Preflight
/// must reject that marker until it is removed or the same asset is restored.
pub(in crate::studio) fn marker_style(
    images: &[u64],
    videos: &[u64],
    audios: &[u64],
) -> impl Fn(&str) -> rune::PillStyle + use<> {
    use paida_ui::{
        paint::c,
        tokens::{ACCENT_SOFT, BLUE, DANGER, DANGER_BG},
    };
    let ids = [("picture", images), ("video", videos), ("audio", audios)]
        .into_iter()
        .flat_map(|(kind, ids)| ids.iter().map(move |id| format!("{kind}-{id}")))
        .collect::<std::collections::BTreeSet<_>>();
    move |key| {
        let valid = ids.contains(key);
        rune::PillStyle::new()
            .bg(c(if valid { ACCENT_SOFT } else { DANGER_BG }))
            .fg(c(if valid { BLUE } else { DANGER }))
    }
}

/// Keep the version suffix readable when a model label cannot fit.
pub(in crate::studio) fn model_caption(name: &str, width: f32) -> String {
    use paida_ui::tabs::measure;
    if measure(name) <= width {
        return name.to_owned();
    }
    let end = name
        .rsplit_once(' ')
        .map(|(_, part)| format!(" {part}"))
        .filter(|s| s.chars().any(|ch| ch.is_ascii_digit()) && measure(s) <= width * 0.48)
        .unwrap_or_default();
    let mut room = width - measure("…") - measure(&end);
    let mut short = String::new();
    for ch in name.chars() {
        room -= measure(&ch.to_string());
        if room < 0. {
            break;
        }
        short.push(ch);
    }
    format!("{}…{end}", short.trim_end())
}
