//! Cached runtime parameter limits projected from `paida_generation::provider_parameters`
//! for `Driver::Plugin` providers. Never invoked inside hot draw paths.
use paida_feature_connect::VideoProfileView;
use paida_generation::{Capability, Dimensions, Driver, Profile, provider_parameters};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::studio) struct ImagePair {
    pub ratio: String,
    pub resolution: String,
    pub dimensions: Option<Dimensions>,
    pub max_inputs: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LimitKey {
    service_id: String,
    plugin_sha256: Option<String>,
    model_id: String,
    capability: Capability,
}

impl LimitKey {
    pub(super) fn new(profile: &Profile, model_id: &str, capability: Capability) -> Self {
        Self {
            service_id: profile.id.clone(),
            plugin_sha256: profile.plugin.as_ref().map(|p| p.sha256.clone()),
            model_id: model_id.to_owned(),
            capability,
        }
    }
}

/// Narrowed runtime parameter metadata returned by `provider_parameters` for plugins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::studio) struct DynamicLimits {
    pub durations: Option<Vec<u32>>,
    pub resolutions: Option<Vec<String>>,
    pub aspect_ratios: Option<Vec<String>>,
    pub video_profiles: Option<Vec<VideoProfileView>>,
    pub image_profiles: Option<Vec<ImagePair>>,
    pub supports_audio_toggle: Option<bool>,
    pub max_input_images: Option<usize>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(in crate::studio) struct DynamicLimitsCache {
    key: Option<LimitKey>,
    limits: DynamicLimits,
    evals: u64,
}

impl DynamicLimitsCache {
    pub(super) fn get(
        &self,
        profile: &Profile,
        model_id: &str,
        cap: Capability,
    ) -> Option<&DynamicLimits> {
        let key = LimitKey::new(profile, model_id, cap);
        (self.key.as_ref() == Some(&key)).then_some(&self.limits)
    }

    pub(super) fn ensure(
        &mut self,
        profile: &Profile,
        model_id: &str,
        cap: Capability,
    ) -> &DynamicLimits {
        let key = LimitKey::new(profile, model_id, cap);
        if self.key.as_ref() != Some(&key) {
            self.limits = fetch_dynamic_limits(profile, model_id, cap);
            if profile.driver == Driver::Plugin {
                self.evals = self.evals.saturating_add(1);
            }
            self.key = Some(key);
        }
        &self.limits
    }

    pub(super) fn clear(&mut self) {
        self.key = None;
        self.limits = DynamicLimits::default();
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(super) fn evals(&self) -> u64 {
        self.evals
    }
}

fn fetch_dynamic_limits(profile: &Profile, model_id: &str, cap: Capability) -> DynamicLimits {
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

pub(super) fn push_unique(out: &mut Vec<String>, val: &str) {
    if !out.iter().any(|x| x == val) {
        out.push(val.to_owned());
    }
}

pub(super) fn dedup_str(values: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for v in values {
        push_unique(&mut out, v);
    }
    out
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
                out.push(VideoProfileView {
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
                let width = d.get("width")?.as_u64()? as u32;
                let height = d.get("height")?.as_u64()? as u32;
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
