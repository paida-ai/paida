//! Video duration x resolution -> aspect ratio cascade, independent audio
//! selection state, and quote presentation distinguishing `Unknown` from `Free`.
use crate::picker::PickerCapability;

/// Mirrors `paida_generation::VideoProfile` for pure UI cascade filtering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoProfileView {
    pub seconds: u32,
    pub resolution: String,
    pub aspect_ratios: Vec<String>,
}

/// Complete legal parameter matrix for one video model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoCascade {
    pub profiles: Vec<VideoProfileView>,
    pub fallback_durations: Vec<u32>,
    pub fallback_resolutions: Vec<String>,
    pub fallback_ratios: Vec<String>,
    pub supports_audio_toggle: bool,
}

impl VideoCascade {
    pub fn legal_durations(&self) -> Vec<u32> {
        if !self.profiles.is_empty() {
            let mut out = Vec::new();
            for vp in &self.profiles {
                if !out.contains(&vp.seconds) {
                    out.push(vp.seconds);
                }
            }
            return out;
        }
        dedup_u32(&self.fallback_durations)
    }

    pub fn legal_resolutions(&self, seconds: Option<u32>) -> Vec<String> {
        if !self.profiles.is_empty() {
            let mut out = Vec::new();
            for vp in &self.profiles {
                if seconds.is_none_or(|s| vp.seconds == s) {
                    push_unique(&mut out, &vp.resolution);
                }
            }
            return out;
        }
        dedup_str(&self.fallback_resolutions)
    }

    /// Returns `(legal_ratios, matched, unconstrained)` for `(seconds, resolution)`.
    pub fn legal_ratios_meta(
        &self,
        seconds: Option<u32>,
        resolution: Option<&str>,
    ) -> (Vec<String>, bool, bool) {
        if self.profiles.is_empty() {
            let ratios = dedup_str(&self.fallback_ratios);
            let unconstrained = ratios.is_empty();
            return (ratios, true, unconstrained);
        }
        let matches: Vec<&VideoProfileView> = self
            .profiles
            .iter()
            .filter(|vp| seconds.is_none_or(|s| vp.seconds == s))
            .filter(|vp| resolution.is_none_or(|r| vp.resolution == r))
            .collect();
        if matches.is_empty() {
            return (vec![], false, false);
        }
        let mut ratios = Vec::new();
        let mut unconstrained = false;
        for vp in matches {
            if vp.aspect_ratios.is_empty() {
                if self.fallback_ratios.is_empty() {
                    unconstrained = true;
                } else {
                    for r in &self.fallback_ratios {
                        push_unique(&mut ratios, r);
                    }
                }
            } else {
                for r in &vp.aspect_ratios {
                    push_unique(&mut ratios, r);
                }
            }
        }
        (ratios, true, unconstrained)
    }

    pub fn legal_ratios(&self, seconds: Option<u32>, resolution: Option<&str>) -> Vec<String> {
        self.legal_ratios_meta(seconds, resolution).0
    }

    pub fn is_valid_combo(
        &self,
        seconds: Option<u32>,
        resolution: Option<&str>,
        ratio: Option<&str>,
    ) -> bool {
        if self.profiles.is_empty() {
            let dur_ok = seconds.is_none_or(|s| {
                self.fallback_durations.is_empty() || self.fallback_durations.contains(&s)
            });
            let res_ok = resolution.is_none_or(|r| {
                self.fallback_resolutions.is_empty()
                    || self.fallback_resolutions.iter().any(|x| x == r)
            });
            let ratio_ok = ratio.is_none_or(|r| {
                self.fallback_ratios.is_empty() || self.fallback_ratios.iter().any(|x| x == r)
            });
            return dur_ok && res_ok && ratio_ok;
        }
        if let Some(s) = seconds
            && !self.profiles.iter().any(|vp| vp.seconds == s)
        {
            return false;
        }
        if let Some(res) = resolution
            && !self
                .profiles
                .iter()
                .any(|vp| seconds.is_none_or(|s| vp.seconds == s) && vp.resolution == res)
        {
            return false;
        }
        let (ratios, matched, unconstrained) = self.legal_ratios_meta(seconds, resolution);
        if !matched {
            return false;
        }
        if let Some(r) = ratio
            && !unconstrained
            && !ratios.is_empty()
            && !ratios.iter().any(|x| x == r)
        {
            return false;
        }
        true
    }
}

/// Active video selection reconciled strictly against a [`VideoCascade`] on
/// explicit user actions (never mutating historical restore snapshots).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoSelection {
    pub seconds: Option<u32>,
    pub resolution: Option<String>,
    pub aspect_ratio: Option<String>,
    pub generate_audio: Option<bool>,
}

impl VideoSelection {
    pub fn reconcile(&mut self, cascade: &VideoCascade) {
        let durations = cascade.legal_durations();
        if !durations.is_empty() && !self.seconds.is_some_and(|s| durations.contains(&s)) {
            self.seconds = durations.first().copied();
        }
        let resolutions = cascade.legal_resolutions(self.seconds);
        if !resolutions.is_empty()
            && !self
                .resolution
                .as_deref()
                .is_some_and(|r| resolutions.iter().any(|x| x == r))
        {
            self.resolution = resolutions.first().cloned();
        }
        let (ratios, matched, unconstrained) =
            cascade.legal_ratios_meta(self.seconds, self.resolution.as_deref());
        if matched
            && !unconstrained
            && !ratios.is_empty()
            && !self
                .aspect_ratio
                .as_deref()
                .is_some_and(|r| ratios.iter().any(|x| x == r))
        {
            self.aspect_ratio = ratios.first().cloned();
        }
        if !cascade.supports_audio_toggle {
            self.generate_audio = None;
        }
    }

    pub fn apply_duration(&mut self, seconds: Option<u32>, cascade: &VideoCascade) {
        self.seconds = seconds;
        self.reconcile(cascade);
    }

    pub fn apply_resolution(&mut self, resolution: Option<String>, cascade: &VideoCascade) {
        self.resolution = resolution;
        self.reconcile(cascade);
    }

    pub fn apply_ratio(&mut self, ratio: Option<String>, cascade: &VideoCascade) {
        let (ratios, matched, unconstrained) =
            cascade.legal_ratios_meta(self.seconds, self.resolution.as_deref());
        if let Some(ref r) = ratio
            && matched
            && !unconstrained
            && !ratios.is_empty()
            && !ratios.iter().any(|x| x == r)
        {
            return;
        }
        self.aspect_ratio = ratio;
    }
}

/// Independent audio selection state (separate from video `generate_audio`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioSelection {
    pub capability: PickerCapability,
    pub voice: Option<String>,
    pub seconds: Option<u32>,
}

impl Default for AudioSelection {
    fn default() -> Self {
        Self {
            capability: PickerCapability::Speech,
            voice: None,
            seconds: None,
        }
    }
}

impl AudioSelection {
    pub fn reconcile(&mut self, allowed_voices: &[String], allowed_durations: &[u32]) {
        if !self.capability.is_audio() {
            self.capability = PickerCapability::Speech;
        }
        if !allowed_voices.is_empty()
            && !self
                .voice
                .as_deref()
                .is_some_and(|v| allowed_voices.iter().any(|x| x == v))
        {
            self.voice = allowed_voices.first().cloned();
        }
        if self.capability == PickerCapability::Speech {
            self.seconds = None;
        } else if !allowed_durations.is_empty()
            && !self.seconds.is_some_and(|s| allowed_durations.contains(&s))
        {
            self.seconds = allowed_durations.first().copied();
        }
    }
}

/// Explicit quote presentation state: `Unknown` is always distinct from `Free`.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum QuoteState {
    #[default]
    NotApplicable,
    Unknown,
    Free {
        unit: String,
        detail: Option<String>,
    },
    Priced {
        amount: f64,
        unit: String,
        detail: Option<String>,
    },
    Error(String),
}

impl QuoteState {
    /// Classifies a numeric plugin quote without conflating missing/invalid quotes with free.
    pub fn from_estimate(estimate: Option<(f64, String, Option<String>)>) -> Self {
        match estimate {
            None => Self::Unknown,
            Some((amount, unit, detail)) if amount.is_finite() && amount == 0.0 => {
                Self::Free { unit, detail }
            }
            Some((amount, unit, detail)) if amount.is_finite() && amount > 0.0 => Self::Priced {
                amount,
                unit,
                detail,
            },
            Some(_) => Self::Unknown,
        }
    }

    pub fn is_free(&self) -> bool {
        matches!(self, Self::Free { .. })
    }

    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::NotApplicable | Self::Unknown)
    }

    pub fn display_label(&self) -> String {
        match self {
            Self::NotApplicable => "费用由服务商决定".into(),
            Self::Unknown => "费用未知（未提供估算）".into(),
            Self::Free { detail, .. } => match detail.as_deref().filter(|s| !s.trim().is_empty()) {
                Some(d) => format!("估算免费 · {d}"),
                None => "估算免费".into(),
            },
            Self::Priced {
                amount,
                unit,
                detail,
            } => {
                let base = if unit.trim().is_empty() {
                    format!("估算 {amount:.4}")
                } else {
                    format!("估算 {amount:.4} {unit}")
                };
                match detail.as_deref().filter(|s| !s.trim().is_empty()) {
                    Some(d) => format!("{base} · {d}"),
                    None => base,
                }
            }
            Self::Error(msg) => format!("报价不可用 · {msg}"),
        }
    }
}

fn push_unique(out: &mut Vec<String>, val: &str) {
    if !out.iter().any(|x| x == val) {
        out.push(val.to_owned());
    }
}

fn dedup_str(values: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for v in values {
        push_unique(&mut out, v);
    }
    out
}

fn dedup_u32(values: &[u32]) -> Vec<u32> {
    let mut out = Vec::new();
    for &v in values {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}
