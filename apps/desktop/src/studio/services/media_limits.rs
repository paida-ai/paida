//! Scope cached plugin choices to a specific provider, model and capability.
//! Fetch limits on interaction only, never from the drawing path.
pub(in crate::studio) use paida_generation::media_limits::{DynamicLimits, ImagePair};
use paida_generation::{Capability, Driver, Profile, media_limits::fetch_dynamic_limits};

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
