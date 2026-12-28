//! Media tuple reconciliation, quote cache keying, and truthful fee formatting
//! shared by canvas review (`submit.rs`) and standalone creation (`creation/`).
use super::discovery;
pub(super) use super::media_limits::{DynamicLimits, DynamicLimitsCache, ImagePair};
use super::media_limits::{dedup_str, push_unique};
use paida_feature_connect::{QuoteState, VideoCascade, VideoProfileView, VideoSelection};
use paida_generation::{AudioControl, Capability, Dimensions, ModelEntry, Profile};

/// Active media generation tuple shared across review and standalone flows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::studio) struct MediaTuple {
    pub seconds: Option<u32>,
    pub resolution: Option<String>,
    pub aspect_ratio: Option<String>,
    pub generate_audio: Option<bool>,
}

/// Combined legal matrix derived from `ModelEntry` plus optional cached plugin limits.
#[derive(Clone, Debug)]
pub(in crate::studio) struct MediaConstraints {
    pub capability: Capability,
    pub is_video: bool,
    pub is_mask: bool,
    pub video_cascade: VideoCascade,
    pub image_pairs: Vec<ImagePair>,
    pub fallback_resolutions: Vec<String>,
    pub fallback_ratios: Vec<String>,
    pub supports_audio_toggle: bool,
    pub base_max_inputs: usize,
    pub dynamic_error: Option<String>,
}

impl MediaConstraints {
    pub(in crate::studio) fn build(
        profile: &Profile,
        model: &ModelEntry,
        capability: Capability,
        dynamic: Option<&DynamicLimits>,
    ) -> Self {
        let is_video = capability.video();
        let is_mask = capability.mask();
        let mut base_max = profile.model_reference_limit(model);
        if let Some(dmax) = dynamic.and_then(|d| d.max_input_images) {
            base_max = base_max.min(dmax);
        }
        let dynamic_error = dynamic.and_then(|d| d.error.clone());
        if is_video {
            let cascade = overlay_video_cascade(model, dynamic);
            let supports_audio_toggle = !is_mask
                && model.audio_control == AudioControl::Toggle
                && cascade.supports_audio_toggle;
            return Self {
                capability,
                is_video: true,
                is_mask,
                video_cascade: cascade,
                image_pairs: Vec::new(),
                fallback_resolutions: Vec::new(),
                fallback_ratios: Vec::new(),
                supports_audio_toggle,
                base_max_inputs: base_max,
                dynamic_error,
            };
        }

        let (pairs, fallback_res, fallback_ratios) =
            overlay_image_matrix(model, capability, dynamic);
        Self {
            capability,
            is_video: false,
            is_mask,
            video_cascade: VideoCascade::default(),
            image_pairs: pairs,
            fallback_resolutions: fallback_res,
            fallback_ratios,
            supports_audio_toggle: false,
            base_max_inputs: base_max,
            dynamic_error,
        }
    }

    pub(super) fn has_image_matrix(&self) -> bool {
        !self.is_video
            && !self.is_mask
            && (!self.image_pairs.is_empty()
                || !self.fallback_resolutions.is_empty()
                || !self.fallback_ratios.is_empty())
    }

    pub(in crate::studio) fn legal_durations(&self) -> Vec<u32> {
        if self.is_video {
            self.video_cascade.legal_durations()
        } else {
            Vec::new()
        }
    }

    pub(in crate::studio) fn legal_resolutions(&self, seconds: Option<u32>) -> Vec<String> {
        if self.is_mask {
            return Vec::new();
        }
        if self.is_video {
            return self.video_cascade.legal_resolutions(seconds);
        }
        self.all_image_resolutions()
    }

    /// Returns `(ratios, constrained)` for the active `(seconds, resolution)`.
    pub(in crate::studio) fn legal_ratios(
        &self,
        seconds: Option<u32>,
        resolution: Option<&str>,
    ) -> (Vec<String>, bool) {
        if self.is_mask {
            return (Vec::new(), false);
        }
        if self.is_video {
            let (list, matched, unconstrained) =
                self.video_cascade.legal_ratios_meta(seconds, resolution);
            if matched && !unconstrained && !list.is_empty() {
                return (list, true);
            }
            return (list, false);
        }
        if !self.image_pairs.is_empty() {
            let mut out = Vec::new();
            for p in &self.image_pairs {
                if resolution.is_none_or(|res| p.resolution == res) {
                    push_unique(&mut out, &p.ratio);
                }
            }
            if out.is_empty() {
                for p in &self.image_pairs {
                    push_unique(&mut out, &p.ratio);
                }
            }
            return (out.clone(), !out.is_empty());
        }
        (!self.fallback_ratios.is_empty())
            .then(|| (self.fallback_ratios.clone(), true))
            .unwrap_or_else(|| (Vec::new(), false))
    }

    pub(super) fn all_image_ratios(&self) -> Vec<String> {
        if !self.image_pairs.is_empty() {
            let mut out = Vec::new();
            for p in &self.image_pairs {
                push_unique(&mut out, &p.ratio);
            }
            return out;
        }
        self.fallback_ratios.clone()
    }

    pub(super) fn all_image_resolutions(&self) -> Vec<String> {
        if !self.image_pairs.is_empty() {
            let mut out = Vec::new();
            for p in &self.image_pairs {
                push_unique(&mut out, &p.resolution);
            }
            return out;
        }
        self.fallback_resolutions.clone()
    }

    pub(super) fn max_inputs_for(&self, ratio: Option<&str>, resolution: Option<&str>) -> usize {
        if self.capability == Capability::Edit
            && !self.image_pairs.is_empty()
            && (ratio.is_some() || resolution.is_some())
            && let Some(max_in) = self
                .image_pairs
                .iter()
                .filter(|p| {
                    ratio.is_none_or(|r| p.ratio == r)
                        && resolution.is_none_or(|res| p.resolution == res)
                })
                .filter_map(|p| p.max_inputs)
                .max()
        {
            return self.base_max_inputs.min(max_in);
        }
        self.base_max_inputs
    }

    pub(super) fn is_valid_tuple(&self, tuple: &MediaTuple) -> bool {
        if self.dynamic_error.is_some() {
            return false;
        }
        if self.is_mask {
            return true;
        }
        if self.is_video {
            if tuple.generate_audio.is_some() && !self.supports_audio_toggle {
                return false;
            }
            return self.video_cascade.is_valid_combo(
                tuple.seconds,
                tuple.resolution.as_deref(),
                tuple.aspect_ratio.as_deref(),
            );
        }
        if tuple.generate_audio.is_some() || tuple.seconds.is_some() {
            return false;
        }
        if let Some(res) = tuple.resolution.as_deref()
            && !self.fallback_resolutions.is_empty()
            && !self.fallback_resolutions.iter().any(|x| x == res)
        {
            return false;
        }
        if let Some(ratio) = tuple.aspect_ratio.as_deref()
            && !self.fallback_ratios.is_empty()
            && !self.fallback_ratios.iter().any(|x| x == ratio)
        {
            return false;
        }
        if !self.image_pairs.is_empty()
            && (tuple.resolution.is_some() || tuple.aspect_ratio.is_some())
        {
            return self.image_pairs.iter().any(|p| {
                tuple.aspect_ratio.as_deref().is_none_or(|r| p.ratio == r)
                    && tuple
                        .resolution
                        .as_deref()
                        .is_none_or(|res| p.resolution == res)
            });
        }
        true
    }

    /// Reconciles `(seconds, resolution, aspect_ratio, generate_audio)` against
    /// declared legal choices. When `preserve_auto_ratio` is true, an omitted
    /// ratio (`None`) stays omitted instead of snapping to the first ratio.
    pub(in crate::studio) fn reconcile_tuple(
        &self,
        mut tuple: MediaTuple,
        fallback_seconds: Option<u32>,
        preserve_auto_ratio: bool,
    ) -> MediaTuple {
        if self.is_mask {
            return MediaTuple::default();
        }
        if self.is_video {
            let durations = self.legal_durations();
            if !durations.is_empty() {
                if !tuple.seconds.is_some_and(|s| durations.contains(&s)) {
                    tuple.seconds = fallback_seconds
                        .filter(|s| durations.contains(s))
                        .or_else(|| durations.first().copied());
                }
            } else if tuple.seconds.is_none() {
                tuple.seconds = fallback_seconds;
            }
            let keep_none_ratio = preserve_auto_ratio && tuple.aspect_ratio.is_none();
            let mut vs = VideoSelection {
                seconds: tuple.seconds,
                resolution: tuple.resolution,
                aspect_ratio: tuple.aspect_ratio,
                generate_audio: tuple.generate_audio,
            };
            vs.reconcile(&self.video_cascade);
            if keep_none_ratio {
                vs.aspect_ratio = None;
            }
            return MediaTuple {
                seconds: vs.seconds,
                resolution: vs.resolution,
                aspect_ratio: vs.aspect_ratio,
                generate_audio: vs.generate_audio,
            };
        }

        tuple.seconds = None;
        tuple.generate_audio = None;
        if !self.has_image_matrix() {
            tuple.resolution = None;
            tuple.aspect_ratio = None;
            return tuple;
        }
        let all_res = self.all_image_resolutions();
        let all_ratios = self.all_image_ratios();
        if let Some(ref res) = tuple.resolution
            && !all_res.is_empty()
            && !all_res.iter().any(|x| x == res)
        {
            tuple.resolution = all_res.first().cloned();
        } else if tuple.resolution.is_none() && !preserve_auto_ratio && !all_res.is_empty() {
            tuple.resolution = all_res.first().cloned();
        }
        if let Some(ref ar) = tuple.aspect_ratio
            && !all_ratios.is_empty()
            && !all_ratios.iter().any(|x| x == ar)
        {
            tuple.aspect_ratio = None;
        }
        if !self.image_pairs.is_empty() {
            let valid = self.image_pairs.iter().any(|p| {
                tuple.aspect_ratio.as_deref().is_none_or(|r| p.ratio == r)
                    && tuple
                        .resolution
                        .as_deref()
                        .is_none_or(|res| p.resolution == res)
            });
            if !valid {
                if let Some(ref res) = tuple.resolution
                    && let Some(hit) = self.image_pairs.iter().find(|p| p.resolution == *res)
                {
                    tuple.aspect_ratio = if preserve_auto_ratio && tuple.aspect_ratio.is_none() {
                        None
                    } else {
                        Some(hit.ratio.clone())
                    };
                } else if let Some(first) = self.image_pairs.first() {
                    tuple.resolution = Some(first.resolution.clone());
                    tuple.aspect_ratio = if preserve_auto_ratio && tuple.aspect_ratio.is_none() {
                        None
                    } else {
                        Some(first.ratio.clone())
                    };
                }
            } else if tuple.aspect_ratio.is_none() && !preserve_auto_ratio {
                let (ratios, constrained) = self.legal_ratios(None, tuple.resolution.as_deref());
                if constrained {
                    tuple.aspect_ratio = ratios.first().cloned();
                }
            }
        } else if tuple.aspect_ratio.is_none() && !preserve_auto_ratio && !all_ratios.is_empty() {
            tuple.aspect_ratio = all_ratios.first().cloned();
        }
        tuple
    }

    pub(super) fn apply_duration(
        &self,
        current: MediaTuple,
        seconds: u32,
        preserve_auto_ratio: bool,
    ) -> MediaTuple {
        let mut next = current;
        next.seconds = Some(seconds);
        self.reconcile_tuple(next, Some(seconds), preserve_auto_ratio)
    }

    pub(super) fn apply_resolution(
        &self,
        current: MediaTuple,
        resolution: Option<String>,
        preserve_auto_ratio: bool,
    ) -> MediaTuple {
        if !self.is_video
            && let Some(ref res) = resolution
            && !self.image_pairs.is_empty()
        {
            if !self.image_pairs.iter().any(|p| p.resolution == *res) {
                return current;
            }
            let mut next = current;
            next.resolution = Some(res.clone());
            if let Some(ref ar) = next.aspect_ratio
                && !self
                    .image_pairs
                    .iter()
                    .any(|p| p.resolution == *res && p.ratio == *ar)
            {
                next.aspect_ratio = self
                    .image_pairs
                    .iter()
                    .find(|p| p.resolution == *res)
                    .map(|p| p.ratio.clone());
            }
            return next;
        }
        let fallback_seconds = current.seconds;
        let mut next = current;
        next.resolution = resolution;
        self.reconcile_tuple(next, fallback_seconds, preserve_auto_ratio)
    }

    pub(super) fn apply_ratio(
        &self,
        current: MediaTuple,
        ratio: Option<String>,
        preserve_auto_ratio: bool,
    ) -> MediaTuple {
        if self.is_video {
            let mut next = current;
            let mut vs = VideoSelection {
                seconds: next.seconds,
                resolution: next.resolution.clone(),
                aspect_ratio: next.aspect_ratio.clone(),
                generate_audio: next.generate_audio,
            };
            vs.apply_ratio(ratio, &self.video_cascade);
            next.aspect_ratio = vs.aspect_ratio;
            return next;
        }
        let Some(ref ar) = ratio else {
            let mut next = current;
            next.aspect_ratio = None;
            return next;
        };
        if !self.image_pairs.is_empty() {
            if !self.image_pairs.iter().any(|p| p.ratio == *ar) {
                return current;
            }
            let mut next = current;
            next.aspect_ratio = Some(ar.clone());
            if let Some(ref res) = next.resolution
                && !self
                    .image_pairs
                    .iter()
                    .any(|p| p.ratio == *ar && p.resolution == *res)
            {
                next.resolution = self
                    .image_pairs
                    .iter()
                    .find(|p| p.ratio == *ar)
                    .map(|p| p.resolution.clone());
            }
            return next;
        }
        if !self.fallback_ratios.is_empty() && !self.fallback_ratios.iter().any(|x| x == ar) {
            return current;
        }
        let mut next = current;
        next.aspect_ratio = Some(ar.clone());
        self.reconcile_tuple(next, None, preserve_auto_ratio)
    }

    pub(in crate::studio) fn dimensions_for(
        &self,
        ratio: &str,
        resolution: &str,
    ) -> Option<Dimensions> {
        self.image_pairs
            .iter()
            .find(|p| p.ratio == ratio && p.resolution == resolution)
            .and_then(|p| p.dimensions)
    }
}

fn overlay_video_cascade(model: &ModelEntry, dynamic: Option<&DynamicLimits>) -> VideoCascade {
    let mut cascade = discovery::project_video_cascade(model);
    let Some(dyn_lim) = dynamic else {
        return cascade;
    };
    if let Some(dvps) = dyn_lim.video_profiles.as_ref().filter(|v| !v.is_empty()) {
        if cascade.profiles.is_empty() {
            cascade.profiles = dvps
                .iter()
                .map(|vp| VideoProfileView {
                    seconds: vp.seconds,
                    resolution: vp.resolution.clone(),
                    aspect_ratios: vp.aspect_ratios.clone(),
                })
                .collect();
        } else {
            let mut filtered = Vec::new();
            for vp in dvps {
                if !cascade.is_valid_combo(Some(vp.seconds), Some(&vp.resolution), None) {
                    continue;
                }
                let (base_ratios, matched, unconstrained) =
                    cascade.legal_ratios_meta(Some(vp.seconds), Some(&vp.resolution));
                if !matched {
                    continue;
                }
                let aspect_ratios = if unconstrained || base_ratios.is_empty() {
                    vp.aspect_ratios.clone()
                } else if vp.aspect_ratios.is_empty() {
                    base_ratios
                } else {
                    vp.aspect_ratios
                        .iter()
                        .filter(|r| base_ratios.iter().any(|b| b == *r))
                        .cloned()
                        .collect()
                };
                if !aspect_ratios.is_empty() || (vp.aspect_ratios.is_empty() && unconstrained) {
                    filtered.push(VideoProfileView {
                        seconds: vp.seconds,
                        resolution: vp.resolution.clone(),
                        aspect_ratios,
                    });
                }
            }
            cascade.profiles = filtered;
        }
    } else {
        if let Some(dd) = dyn_lim.durations.as_ref().filter(|v| !v.is_empty()) {
            if !cascade.profiles.is_empty() {
                cascade.profiles.retain(|vp| dd.contains(&vp.seconds));
            } else if cascade.fallback_durations.is_empty() {
                cascade.fallback_durations = dd.clone();
            } else {
                cascade.fallback_durations.retain(|s| dd.contains(s));
            }
        }
        if let Some(dr) = dyn_lim.resolutions.as_ref().filter(|v| !v.is_empty()) {
            if !cascade.profiles.is_empty() {
                cascade
                    .profiles
                    .retain(|vp| dr.iter().any(|x| x == &vp.resolution));
            } else if cascade.fallback_resolutions.is_empty() {
                cascade.fallback_resolutions = dr.clone();
            } else {
                cascade
                    .fallback_resolutions
                    .retain(|r| dr.iter().any(|x| x == r));
            }
        }
        if let Some(da) = dyn_lim.aspect_ratios.as_ref().filter(|v| !v.is_empty())
            && cascade.profiles.is_empty()
        {
            if cascade.fallback_ratios.is_empty() {
                cascade.fallback_ratios = da.clone();
            } else {
                cascade
                    .fallback_ratios
                    .retain(|r| da.iter().any(|x| x == r));
            }
        }
    }
    if let Some(flag) = dyn_lim.supports_audio_toggle {
        cascade.supports_audio_toggle = cascade.supports_audio_toggle && flag;
    }
    cascade
}

fn overlay_image_matrix(
    model: &ModelEntry,
    capability: Capability,
    dynamic: Option<&DynamicLimits>,
) -> (Vec<ImagePair>, Vec<String>, Vec<String>) {
    let mut pairs: Vec<ImagePair> = match capability {
        Capability::Edit | Capability::Inpaint | Capability::Panorama => model
            .edit_profiles
            .iter()
            .map(|p| ImagePair {
                ratio: p.ratio.clone(),
                resolution: p.resolution.clone(),
                dimensions: Some(p.dimensions),
                max_inputs: p.max_inputs,
            })
            .collect(),
        Capability::Image => model
            .image_profiles
            .iter()
            .map(|p| ImagePair {
                ratio: p.ratio.clone(),
                resolution: p.resolution.clone(),
                dimensions: Some(p.dimensions),
                max_inputs: None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut fallback_res = dedup_str(&model.resolutions);
    let mut fallback_ratios = dedup_str(&model.aspect_ratios);
    if let Some(dyn_lim) = dynamic {
        if let Some(dpairs) = dyn_lim.image_profiles.as_ref().filter(|v| !v.is_empty()) {
            if pairs.is_empty() {
                pairs = dpairs.clone();
            } else {
                let mut filtered = Vec::new();
                for dp in dpairs {
                    if let Some(bp) = pairs
                        .iter()
                        .find(|b| b.ratio == dp.ratio && b.resolution == dp.resolution)
                    {
                        let max_inputs = match (bp.max_inputs, dp.max_inputs) {
                            (Some(a), Some(b)) => Some(a.min(b)),
                            (a, b) => a.or(b),
                        };
                        filtered.push(ImagePair {
                            ratio: dp.ratio.clone(),
                            resolution: dp.resolution.clone(),
                            dimensions: dp.dimensions.or(bp.dimensions),
                            max_inputs,
                        });
                    }
                }
                pairs = filtered;
            }
        } else {
            if let Some(dr) = dyn_lim.resolutions.as_ref().filter(|v| !v.is_empty()) {
                if !pairs.is_empty() {
                    pairs.retain(|p| dr.iter().any(|x| x == &p.resolution));
                } else if fallback_res.is_empty() {
                    fallback_res = dr.clone();
                } else {
                    fallback_res.retain(|r| dr.iter().any(|x| x == r));
                }
            }
            if let Some(da) = dyn_lim.aspect_ratios.as_ref().filter(|v| !v.is_empty()) {
                if !pairs.is_empty() {
                    pairs.retain(|p| da.iter().any(|x| x == &p.ratio));
                } else if fallback_ratios.is_empty() {
                    fallback_ratios = da.clone();
                } else {
                    fallback_ratios.retain(|r| da.iter().any(|x| x == r));
                }
            }
        }
    }
    (pairs, fallback_res, fallback_ratios)
}

/// Non-sensitive cache key for metadata-only quotes (never includes prompt text,
/// credentials, endpoints, seeds, or raw media bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::studio) struct QuoteKey {
    pub service_id: String,
    pub plugin_sha256: Option<String>,
    pub model_id: String,
    pub capability: Capability,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub seconds: Option<u32>,
    pub generate_audio: Option<bool>,
    pub image_count: usize,
    pub has_mask: bool,
    pub performance_mode: Option<paida_generation::PerformanceMode>,
    pub lip_sync_window: Option<paida_generation::LipSyncWindow>,
}

impl QuoteKey {
    pub(super) fn new(
        profile: &Profile,
        model_id: &str,
        capability: Capability,
        tuple: &MediaTuple,
        image_count: usize,
        has_mask: bool,
    ) -> Self {
        Self {
            service_id: profile.id.clone(),
            plugin_sha256: profile.plugin.as_ref().map(|p| p.sha256.clone()),
            model_id: model_id.to_owned(),
            capability,
            aspect_ratio: tuple.aspect_ratio.clone(),
            resolution: tuple.resolution.clone(),
            seconds: tuple.seconds,
            generate_audio: tuple.generate_audio,
            image_count,
            has_mask,
            performance_mode: None,
            lip_sync_window: None,
        }
    }

    pub(super) fn with_dialogue(
        mut self,
        performance_mode: Option<paida_generation::PerformanceMode>,
        lip_sync_window: Option<paida_generation::LipSyncWindow>,
    ) -> Self {
        self.performance_mode = performance_mode.filter(|m| !m.is_default());
        self.lip_sync_window =
            if self.performance_mode == Some(paida_generation::PerformanceMode::LipSync) {
                lip_sync_window
            } else {
                None
            };
        self
    }
}

/// Formats `QuoteState` truthfully for single or multiple requests.
/// Strictly distinguishes `Unknown` (`null`) from `Free` (`0.0`).
pub(super) fn format_quote_for_count(quote: &QuoteState, count: u32, batched: bool) -> String {
    let n = count.max(1);
    if n == 1 {
        return quote.display_label();
    }
    match quote {
        QuoteState::NotApplicable => {
            if batched {
                format!("费用由服务商决定（将提交 {n} 份独立请求）")
            } else {
                "费用由服务商决定".into()
            }
        }
        QuoteState::Unknown => {
            if batched {
                format!("费用未知（未提供估算，将提交 {n} 份请求）")
            } else {
                "费用未知（未提供估算）".into()
            }
        }
        QuoteState::Free { detail, .. } => {
            let suffix = detail
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|d| format!(" · {d}"))
                .unwrap_or_default();
            if batched {
                format!("估算免费（共 {n} 份）{suffix}")
            } else {
                format!("估算免费（单次请求）{suffix}")
            }
        }
        QuoteState::Priced {
            amount,
            unit,
            detail,
        } => {
            let unit_part = if unit.trim().is_empty() {
                String::new()
            } else {
                format!(" {unit}")
            };
            let suffix = detail
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|d| format!(" · {d}"))
                .unwrap_or_default();
            if batched {
                let total = amount * f64::from(n);
                format!("估算 {total:.4}{unit_part}（{n} 份 × {amount:.4}{unit_part}）{suffix}")
            } else {
                format!("单次估算 {amount:.4}{unit_part}（当前每次发送 1 份请求）{suffix}")
            }
        }
        QuoteState::Error(msg) => format!("报价不可用 · {msg}"),
    }
}

pub(super) fn format_quote_badge(quote: Option<&QuoteState>, count: u32, batched: bool) -> String {
    let Some(quote) = quote else {
        return "待预检".to_owned();
    };
    let n = count.max(1);
    match quote {
        QuoteState::Free { .. } => "估算免费".to_owned(),
        QuoteState::Priced { amount, unit, .. } => {
            let shown = if batched && n > 1 {
                amount * f64::from(n)
            } else {
                *amount
            };
            if unit.trim().is_empty() {
                format!("{shown:.3}")
            } else {
                format!("{shown:.3} {unit}")
            }
        }
        QuoteState::Unknown => "费用未知".to_owned(),
        QuoteState::Error(_) => "报价异常".to_owned(),
        QuoteState::NotApplicable => "本机预检".to_owned(),
    }
}
