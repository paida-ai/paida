//! Convert project, thread and connection state to the model picker and
//! send-consent summary. Only operator-facing labels flow into the components.
use super::{Studio, chat::DIRECTOR_COMPOSER};
use paida_core::{
    conversations::Role,
    generation::{Capability, ModelModality},
};
use paida_feature_composer_input::{ModelChoice, ThreadContext};
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
};

/// Sanitized chat model catalog derived from operator-configured `session.services`.
pub(super) fn chat_models(s: &Studio) -> (Vec<ModelChoice>, Option<String>) {
    let mut out = Vec::new();
    for profile in s.session.services.profiles() {
        if !profile.enabled || !profile.supports(Capability::Chat) {
            continue;
        }
        for model in profile.models_for(Capability::Chat) {
            if model.modality != ModelModality::Text
                || model.text_model.is_none()
                || model.id.trim().is_empty()
            {
                continue;
            }
            let meta = model.text_model.as_ref();
            out.push(ModelChoice {
                service_id: profile.id.clone(),
                service_name: if profile.name.trim().is_empty() {
                    profile.id.clone()
                } else {
                    profile.name.clone()
                },
                model_id: model.id.clone(),
                provider_default: profile.model.trim() == model.id,
                model_label: model.display_name().to_owned(),
                supports_vision: meta.is_some_and(|m| m.supports_vision),
                supports_tools: meta.is_some_and(|m| m.supports_tools),
                reasoning_levels: meta
                    .map(|m| {
                        m.effective_advanced(model.source, &profile.base_url, &model.id)
                            .reasoning_levels
                    })
                    .unwrap_or_default(),
            });
        }
    }
    let default_sid = s
        .session
        .services
        .default_ids()
        .get(&Capability::Chat)
        .cloned();
    (out, default_sid)
}

pub(super) fn services_signature(s: &Studio) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.session.services.issue.hash(&mut hasher);
    s.session.services.managed.hash(&mut hasher);
    for (cap, id) in s.session.services.default_ids() {
        cap.hash(&mut hasher);
        id.hash(&mut hasher);
    }
    for profile in s.session.services.profiles() {
        // Media-only mappings and large workflow graphs cannot receive chat.
        if !profile.supports(Capability::Chat) {
            continue;
        }
        profile.id.hash(&mut hasher);
        profile.name.hash(&mut hasher);
        profile.driver.label().hash(&mut hasher);
        profile.base_url.hash(&mut hasher);
        profile.model.hash(&mut hasher);
        profile.preset_id.hash(&mut hasher);
        profile.enabled.hash(&mut hasher);
        profile.auth_header.hash(&mut hasher);
        profile.capabilities.hash(&mut hasher);
        profile.timeout_seconds.hash(&mut hasher);
        profile.poll_ms.hash(&mut hasher);
        profile.max_references.hash(&mut hasher);
        profile.download_origins.hash(&mut hasher);
        if let Some(cred) = &profile.credential {
            match cred {
                paida_core::generation::Credential::Env(v) => {
                    1u8.hash(&mut hasher);
                    v.hash(&mut hasher);
                }
                paida_core::generation::Credential::File(p) => {
                    2u8.hash(&mut hasher);
                    p.hash(&mut hasher);
                }
                paida_core::generation::Credential::Keychain(k) => {
                    3u8.hash(&mut hasher);
                    k.hash(&mut hasher);
                }
            }
        } else {
            0u8.hash(&mut hasher);
        }
        profile
            .plugin
            .as_ref()
            .map(|p| p.sha256.as_str())
            .hash(&mut hasher);
        if let Ok(bytes) = serde_json::to_vec(&(
            &profile.size,
            &profile.seconds,
            &profile.http,
            &profile.workflow,
            &profile.options,
            &profile.models,
        )) {
            bytes.hash(&mut hasher);
        }
    }
    hasher.finish()
}

pub(super) fn current_thread_context(s: &Studio) -> ThreadContext {
    let project_key = if s.session.storage.project.is_some() {
        let mut hasher = DefaultHasher::new();
        s.session
            .root
            .as_os_str()
            .as_encoded_bytes()
            .hash(&mut hasher);
        format!("proj:{:016x}", hasher.finish())
    } else {
        String::new()
    };
    match s.session.director_current() {
        Some(thread) => ThreadContext {
            project_key,
            thread_id: Some(thread.id),
            thread_service: (!thread.service.trim().is_empty()).then(|| thread.service.clone()),
            thread_model: (!thread.model.trim().is_empty()).then(|| thread.model.clone()),
        },
        None => ThreadContext {
            project_key,
            thread_id: None,
            thread_service: None,
            thread_model: None,
        },
    }
}

pub(super) fn sync_director_context(s: &mut Studio) {
    let context = current_thread_context(s);
    s.shell
        .work
        .slots
        .get_or_default(&DIRECTOR_COMPOSER)
        .sync_context(context);
}

pub(super) struct ThreadSendSummary {
    pub prior_messages: usize,
    pub has_prior_ref_summaries: bool,
    pub has_prior_proposals: bool,
    pub has_prior_tool_results: bool,
    pub prev_service_label: String,
    pub prev_model_label: String,
    pub switched_model: bool,
}

pub(super) fn thread_send_summary(s: &Studio, active: &ModelChoice) -> ThreadSendSummary {
    let Some(thread) = s.session.director_current() else {
        return ThreadSendSummary {
            prior_messages: 0,
            has_prior_ref_summaries: false,
            has_prior_proposals: false,
            has_prior_tool_results: false,
            prev_service_label: String::new(),
            prev_model_label: String::new(),
            switched_model: false,
        };
    };
    let prior_messages = thread
        .messages
        .iter()
        .filter(|m| {
            matches!(m.role, Role::User | Role::Assistant)
                && (!m.text.is_empty() || !m.refs.is_empty() || !m.proposals.is_empty())
        })
        .count();
    let has_prior_ref_summaries = thread
        .messages
        .iter()
        .any(|m| m.role == Role::User && !m.refs.is_empty());
    let has_prior_proposals = thread
        .messages
        .iter()
        .any(|m| m.role == Role::Assistant && !m.proposals.is_empty());
    let has_prior_tool_results = thread.messages.iter().any(|m| m.role == Role::Tool);
    let switched_model = (!thread.service.trim().is_empty() && thread.service != active.service_id)
        || (!thread.model.trim().is_empty() && thread.model != active.model_id);
    let (models, _) = chat_models(s);
    let matched_model = models
        .iter()
        .find(|m| m.matches(&thread.service, &thread.model));
    let matched_svc = models.iter().find(|m| m.service_id == thread.service);
    let prev_service_label = matched_model
        .or(matched_svc)
        .map_or(thread.service.as_str(), ModelChoice::display_service)
        .to_owned();
    let prev_model_label = matched_model
        .map_or(thread.model.as_str(), ModelChoice::display_model)
        .to_owned();
    ThreadSendSummary {
        prior_messages,
        has_prior_ref_summaries,
        has_prior_proposals,
        has_prior_tool_results,
        prev_service_label,
        prev_model_label,
        switched_model,
    }
}
