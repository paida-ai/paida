//! Video duration × resolution → allowed aspect ratios profiles and helpers.
//! Avoids illegal independent cross-products while preserving legacy plain lists.
use super::ModelEntry;
use crate::Result;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VideoProfile {
    pub seconds: u32,
    pub resolution: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aspect_ratios: Vec<String>,
}

impl VideoProfile {
    pub fn validate(&self) -> Result<()> {
        if !(1..=600).contains(&self.seconds) {
            return Err("视频配置时长需在 1 到 600 秒之间".into());
        }
        let res = self.resolution.trim();
        if res.is_empty()
            || res != self.resolution
            || res.len() > 64
            || res.chars().any(char::is_control)
        {
            return Err("视频配置分辨率档位无效".into());
        }
        let mut seen = std::collections::HashSet::new();
        for ratio in &self.aspect_ratios {
            let trimmed = ratio.trim();
            if trimmed.is_empty()
                || trimmed != ratio
                || trimmed.len() > 32
                || trimmed.chars().any(char::is_control)
            {
                return Err("视频配置画幅比例无效".into());
            }
            if !seen.insert(trimmed) {
                return Err(format!("视频配置画幅比例 {trimmed} 重复"));
            }
        }
        Ok(())
    }
}

/// Typed legal video options for UI pickers and preflight checks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VideoOptionSet {
    pub durations: Vec<u32>,
    pub resolutions: Vec<String>,
    pub aspect_ratios: Vec<String>,
    /// True when matching profiles exist without restricting aspect ratios.
    pub ratios_unconstrained: bool,
}

fn push_unique_str(out: &mut Vec<String>, value: &str) {
    if !out.iter().any(|existing| existing == value) {
        out.push(value.to_owned());
    }
}

fn dedup_strings(values: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for v in values {
        push_unique_str(&mut out, v);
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

pub(crate) fn ratios_for_profiles(
    model: &ModelEntry,
    seconds: Option<u32>,
    resolution: Option<&str>,
) -> (Vec<String>, bool, bool) {
    let matches: Vec<&VideoProfile> = model
        .video_profiles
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
            if model.aspect_ratios.is_empty() {
                unconstrained = true;
            } else {
                for r in &model.aspect_ratios {
                    push_unique_str(&mut ratios, r);
                }
            }
        } else {
            for r in &vp.aspect_ratios {
                push_unique_str(&mut ratios, r);
            }
        }
    }
    (ratios, true, unconstrained)
}

impl ModelEntry {
    /// Legal durations (seconds) from `video_profiles` when present, else `durations`.
    pub fn legal_video_durations(&self) -> Vec<u32> {
        if !self.video_profiles.is_empty() {
            let mut out = Vec::new();
            for vp in &self.video_profiles {
                if !out.contains(&vp.seconds) {
                    out.push(vp.seconds);
                }
            }
            return out;
        }
        dedup_u32(&self.durations)
    }

    /// Legal resolutions given an optional selected duration.
    pub fn legal_video_resolutions(&self, seconds: Option<u32>) -> Vec<String> {
        if !self.video_profiles.is_empty() {
            let mut out = Vec::new();
            for vp in &self.video_profiles {
                if seconds.is_none_or(|s| vp.seconds == s) {
                    push_unique_str(&mut out, &vp.resolution);
                }
            }
            return out;
        }
        dedup_strings(&self.resolutions)
    }

    /// Legal aspect ratios for the selected duration × resolution pair.
    /// When a matching `VideoProfile` leaves `aspect_ratios` empty, falls back
    /// to `self.aspect_ratios` (matching Toonflow's `durationResolutionMap` rule).
    pub fn legal_video_ratios(
        &self,
        seconds: Option<u32>,
        resolution: Option<&str>,
    ) -> Vec<String> {
        if !self.video_profiles.is_empty() {
            return ratios_for_profiles(self, seconds, resolution).0;
        }
        dedup_strings(&self.aspect_ratios)
    }

    /// Combined UI option query for video duration, resolution, and aspect ratio.
    pub fn video_options(&self, seconds: Option<u32>, resolution: Option<&str>) -> VideoOptionSet {
        let durations = self.legal_video_durations();
        let resolutions = self.legal_video_resolutions(seconds);
        if !self.video_profiles.is_empty() {
            let (aspect_ratios, matched, unconstrained) =
                ratios_for_profiles(self, seconds, resolution);
            VideoOptionSet {
                durations,
                resolutions,
                aspect_ratios,
                ratios_unconstrained: matched && unconstrained,
            }
        } else {
            let aspect_ratios = dedup_strings(&self.aspect_ratios);
            let unconstrained = aspect_ratios.is_empty();
            VideoOptionSet {
                durations,
                resolutions,
                aspect_ratios,
                ratios_unconstrained: unconstrained,
            }
        }
    }

    /// Strictly validate `(seconds, resolution, aspect_ratio)` against
    /// `video_profiles` (or legacy plain lists when `video_profiles` is empty).
    pub fn validate_video_combo(
        &self,
        seconds: Option<u32>,
        resolution: Option<&str>,
        aspect_ratio: Option<&str>,
    ) -> Result<()> {
        let resolution = match resolution {
            Some(raw) => {
                let t = raw.trim();
                if t.is_empty() {
                    return Err("分辨率档位不能为空".into());
                }
                Some(t)
            }
            None => None,
        };
        let aspect_ratio = match aspect_ratio {
            Some(raw) => {
                let t = raw.trim();
                if t.is_empty() {
                    return Err("画幅比例不能为空".into());
                }
                Some(t)
            }
            None => None,
        };
        if !self.video_profiles.is_empty() {
            if let Some(s) = seconds
                && !self.video_profiles.iter().any(|vp| vp.seconds == s)
            {
                return Err(format!("所选模型不支持 {s} 秒时长"));
            }
            if let Some(res) = resolution {
                let ok = self
                    .video_profiles
                    .iter()
                    .any(|vp| seconds.is_none_or(|s| vp.seconds == s) && vp.resolution == res);
                if !ok {
                    return Err(match seconds {
                        Some(s) => format!("所选模型不支持 {s} 秒与 {res} 的组合"),
                        None => format!("所选模型不支持 {res} 分辨率"),
                    });
                }
            }
            let (ratios, matched, unconstrained) = ratios_for_profiles(self, seconds, resolution);
            if !matched {
                return Err("所选视频时长与分辨率组合不受当前模型支持".into());
            }
            if let Some(ratio) = aspect_ratio
                && !unconstrained
                && !ratios.is_empty()
                && !ratios.iter().any(|r| r == ratio)
            {
                return Err(format!("当前时长与分辨率组合不支持画幅比例 {ratio}"));
            }
            return Ok(());
        }
        if !self.durations.is_empty()
            && let Some(s) = seconds
            && !self.durations.contains(&s)
        {
            return Err(format!("所选模型不支持 {s} 秒时长"));
        }
        if !self.resolutions.is_empty()
            && let Some(res) = resolution
            && !self.resolutions.iter().any(|r| r == res)
        {
            return Err(format!("所选模型不支持 {res} 分辨率"));
        }
        if !self.aspect_ratios.is_empty()
            && let Some(ratio) = aspect_ratio
            && !self.aspect_ratios.iter().any(|r| r == ratio)
        {
            return Err(format!("所选模型不支持画幅比例 {ratio}"));
        }
        Ok(())
    }
}

/// Free helper callable from project/service preflight code.
pub fn validate_video_combination(
    model: &ModelEntry,
    seconds: Option<u32>,
    resolution: Option<&str>,
    aspect_ratio: Option<&str>,
) -> Result<()> {
    model.validate_video_combo(seconds, resolution, aspect_ratio)
}
