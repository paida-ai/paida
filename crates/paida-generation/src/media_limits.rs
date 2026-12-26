//! Runtime constraints for the active capability. A device's model catalogue
//! can be older or less specific than the installed plugin. The native sheet
//! and headless submission both use this same local, non-network hook.
use crate::{Capability, Dimensions, Driver, Profile, Result, VideoProfile, provider_parameters};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImagePair {
    pub ratio: String,
    pub resolution: String,
    pub dimensions: Option<Dimensions>,
    pub max_inputs: Option<usize>,
}

/// Narrowed runtime parameter metadata returned by `provider_parameters` for plugins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DynamicLimits {
    pub durations: Option<Vec<u32>>,
    pub resolutions: Option<Vec<String>>,
    pub aspect_ratios: Option<Vec<String>>,
    pub video_profiles: Option<Vec<VideoProfile>>,
    pub image_profiles: Option<Vec<ImagePair>>,
    pub supports_audio_toggle: Option<bool>,
    pub max_input_images: Option<usize>,
    pub error: Option<String>,
}

pub fn fetch_dynamic_limits(profile: &Profile, model_id: &str, cap: Capability) -> DynamicLimits {
    if profile.driver != Driver::Plugin || model_id.trim().is_empty() {
        return DynamicLimits::default();
    }
    let stop = AtomicBool::new(false);
    let selection = json!({
        "model": model_id,
        "capability": cap,
    });
    match provider_parameters(profile, &selection, &stop) {
        Ok(val) => parse_dynamic_limits(&val),
        Err(err) => DynamicLimits {
            error: Some(err),
            ..DynamicLimits::default()
        },
    }
}

fn push_unique(out: &mut Vec<String>, val: &str) {
    if !out.iter().any(|x| x == val) {
        out.push(val.to_owned());
    }
}

fn parse_string_list(val: Option<&Value>, max_bytes: usize) -> Option<Vec<String>> {
    let arr = val?.as_array()?;
    let mut out = Vec::new();
    for item in arr {
        let Some(raw) = item.as_str() else {
            continue;
        };
        let s = raw.trim();
        if !s.is_empty() && s.len() <= max_bytes && !s.chars().any(char::is_control) {
            push_unique(&mut out, s);
        }
    }
    Some(out)
}

fn parse_dynamic_limits(val: &Value) -> DynamicLimits {
    let Some(obj) = val.as_object() else {
        return DynamicLimits::default();
    };
    let durations = obj.get("durations").and_then(Value::as_array).map(|arr| {
        let mut out = Vec::new();
        for item in arr {
            if let Some(n) = item.as_u64()
                && (1..=600).contains(&n)
            {
                let sec = n as u32;
                if !out.contains(&sec) {
                    out.push(sec);
                }
            }
        }
        out
    });
    let resolutions = parse_string_list(obj.get("resolutions"), 64);
    let aspect_ratios = parse_string_list(obj.get("aspect_ratios"), 32);
    let video_profiles = obj
        .get("video_profiles")
        .and_then(Value::as_array)
        .map(|arr| {
            let mut out = Vec::new();
            for item in arr {
                let Some(vp) = item.as_object() else {
                    continue;
                };
                let Some(secs) = vp
                    .get("seconds")
                    .and_then(Value::as_u64)
                    .filter(|&n| (1..=600).contains(&n))
                    .map(|n| n as u32)
                else {
                    continue;
                };
                let Some(res) = vp
                    .get("resolution")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_control))
                else {
                    continue;
                };
                let ratios = parse_string_list(vp.get("aspect_ratios"), 32).unwrap_or_default();
                out.push(VideoProfile {
                    seconds: secs,
                    resolution: res.to_owned(),
                    aspect_ratios: ratios,
                });
            }
            out
        });
    let image_profiles = obj.get("profiles").and_then(Value::as_array).map(|arr| {
        let mut out = Vec::new();
        for item in arr {
            let Some(p) = item.as_object() else {
                continue;
            };
            let Some(ratio) = p
                .get("ratio")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 32 && !s.chars().any(char::is_control))
            else {
                continue;
            };
            let Some(res) = p
                .get("resolution")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_control))
            else {
                continue;
            };
            let dimensions = p.get("dimensions").and_then(|d| {
                let width = u32::try_from(d.get("width")?.as_u64()?).ok()?;
                let height = u32::try_from(d.get("height")?.as_u64()?).ok()?;
                (Dimensions { width, height }).checked().ok()
            });
            let max_inputs = p
                .get("max_inputs")
                .and_then(Value::as_u64)
                .filter(|&n| n <= 16)
                .map(|n| n as usize);
            out.push(ImagePair {
                ratio: ratio.to_owned(),
                resolution: res.to_owned(),
                dimensions,
                max_inputs,
            });
        }
        out
    });
    let supports_audio_toggle = obj.get("supports_audio_toggle").and_then(Value::as_bool);
    let max_input_images = obj
        .get("max_input_images")
        .and_then(Value::as_u64)
        .filter(|&n| n <= 16)
        .map(|n| n as usize);
    DynamicLimits {
        durations,
        resolutions,
        aspect_ratios,
        video_profiles,
        image_profiles,
        supports_audio_toggle,
        max_input_images,
        error: None,
    }
}

impl DynamicLimits {
    /// Static catalogue checks still apply. The hook may only narrow them.
    pub(crate) fn check(
        &self,
        capability: Capability,
        count: usize,
        seconds: Option<u32>,
        resolution: Option<&str>,
        ratio: Option<&str>,
        audio: Option<bool>,
    ) -> Result<()> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        if let Some(max) = self.max_input_images
            && count > max
        {
            return Err(format!(
                "该模型当前最多支持 {max} 张参考图，已选择 {count} 张"
            ));
        }
        if audio.is_some() && self.supports_audio_toggle == Some(false) {
            return Err("该模型当前不支持切换声音，请使用服务默认".into());
        }
        let matches = if capability.video() {
            if let Some(rows) = self.video_profiles.as_ref().filter(|v| !v.is_empty()) {
                rows.iter().any(|row| {
                    seconds.is_none_or(|s| row.seconds == s)
                        && resolution.is_none_or(|r| row.resolution == r)
                        && allowed(&row.aspect_ratios, ratio)
                })
            } else {
                self.plain_sizes(resolution, ratio)
                    && self.durations.as_ref().is_none_or(|choices| {
                        choices.is_empty() || seconds.is_none_or(|s| choices.contains(&s))
                    })
            }
        } else if let Some(rows) = self.image_profiles.as_ref().filter(|v| !v.is_empty()) {
            rows.iter().any(|row| {
                ratio.is_none_or(|r| row.ratio == r)
                    && resolution.is_none_or(|r| row.resolution == r)
                    && row.max_inputs.is_none_or(|max| count <= max)
            })
        } else {
            self.plain_sizes(resolution, ratio)
        };
        if matches {
            Ok(())
        } else {
            Err("该模型当前不支持所选参数组合，请检查画幅、分辨率、时长或参考数量".into())
        }
    }

    fn plain_sizes(&self, resolution: Option<&str>, ratio: Option<&str>) -> bool {
        self.resolutions
            .as_deref()
            .is_none_or(|v| allowed(v, resolution))
            && self
                .aspect_ratios
                .as_deref()
                .is_none_or(|v| allowed(v, ratio))
    }
}

fn allowed(choices: &[String], actual: Option<&str>) -> bool {
    choices.is_empty() || actual.is_none_or(|s| choices.iter().any(|v| v == s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_profile_rows_are_pairs_not_independent_choices() {
        let limits = parse_dynamic_limits(&json!({
            "profiles":[
                {"resolution":"1K", "ratio":"16:9", "max_inputs":1},
                {"resolution":"2K", "ratio":"1:1", "max_inputs":2}
            ],
            "video_profiles":[
                {"resolution":"720p", "seconds":5, "aspect_ratios":["16:9"]},
                {"resolution":"1080p", "seconds":10, "aspect_ratios":["1:1"]}
            ],
            "supports_audio_toggle":false,
            "max_input_images":2
        }));
        let edit = |count, size, ratio| {
            limits.check(Capability::Edit, count, None, Some(size), Some(ratio), None)
        };
        assert!(edit(1, "1K", "16:9").is_ok());
        assert!(edit(2, "1K", "16:9").is_err());
        assert!(edit(2, "2K", "1:1").is_ok());
        assert!(edit(1, "2K", "16:9").is_err());
        let video = |secs, size, ratio, audio| {
            limits.check(
                Capability::FirstLastFrame,
                2,
                Some(secs),
                Some(size),
                Some(ratio),
                audio,
            )
        };
        assert!(video(5, "720p", "16:9", None).is_ok());
        assert!(video(5, "720p", "16:9", Some(true)).is_err());
        assert!(video(10, "720p", "16:9", None).is_err());
        assert!(video(10, "1080p", "16:9", None).is_err());
    }

    #[test]
    fn runtime_limits_can_narrow_legacy_lists_and_input_count() {
        let limits = parse_dynamic_limits(&json!({
            "aspect_ratios":["3:2"], "durations":[6], "resolutions":["1080p"], "max_input_images":2
        }));
        let check = |count, duration, ratio| {
            limits.check(
                Capability::ReferenceToVideo,
                count,
                Some(duration),
                None,
                ratio,
                None,
            )
        };
        assert!(check(2, 6, Some("3:2")).is_ok());
        assert!(check(3, 6, None).is_err());
        assert!(check(1, 7, None).is_err());
        assert!(check(1, 6, Some("1:1")).is_err());
    }
}
