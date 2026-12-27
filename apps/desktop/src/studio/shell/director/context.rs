//! Convert project, thread and connection state to the model picker and
//! optional send-scope details. Only operator-facing labels flow into the components.
use super::{Studio, chat::DIRECTOR_COMPOSER};
use crate::canvas::Kind;
use paida_core::{
    conversations::Role,
    generation::{Capability, ModelModality},
};
use paida_feature_composer_input::{ModelChoice, ThreadContext};
use paida_feature_mentions::RefScope;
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

fn scope_line(scope: RefScope, include_images: bool) -> String {
    if scope.total == 0 {
        "本次：当前输入（未引用画布节点）".to_string()
    } else if !include_images
        && scope.visual_asset_count > 0
        && scope.deleted_count == 0
        && scope.audio_count == 0
    {
        format!("本次：输入文字和 {} 项引用文字，不含图片像素", scope.total)
    } else {
        format!("本次：当前输入 + {}", scope.describe(include_images))
    }
}

fn reference_name(id: u64, title: &str) -> String {
    // 3D captures share the scene prefix. Keep the distinguishing camera or
    // shot suffix, and the same node number that the operator saw in the draft.
    let title = title.trim();
    let mut parts = title.rsplit('·').map(str::trim).filter(|s| !s.is_empty());
    let leaf = parts.next().unwrap_or_default();
    let name = if leaf == "深度图" {
        parts
            .next()
            .map_or_else(|| leaf.to_owned(), |cam| format!("{cam} · {leaf}"))
    } else if title.chars().count() > 10 {
        leaf.to_owned()
    } else {
        title.to_owned()
    };
    let count = name.chars().count();
    if count > 12 {
        let suffix = name.chars().skip(count - 11).collect::<String>();
        format!("#{id} …{suffix}")
    } else {
        format!("#{id} {name}")
    }
}

/// Let the operator inspect exactly what will be shared before sending,
/// without interposing a separate approval step in the composer.
pub(super) fn scope_hint(s: &Studio, scope: RefScope) -> String {
    let Some(state) = s.shell.work.slots.get(&DIRECTOR_COMPOSER) else {
        return scope.describe(false);
    };
    let include_images = state.include_images();
    let tools_enabled = state.tools_enabled();
    let Some(model) = state.active_model() else {
        return scope.describe(false);
    };
    let history = thread_send_summary(s, model);
    let mut summary = vec![format!(
        "{} · {}",
        model.display_service(),
        model.display_model()
    )];
    if history.switched_model && history.prior_messages > 0 {
        summary.push(format!(
            "将沿用 {} · {} 的对话历史",
            history.prev_service_label, history.prev_model_label
        ));
    }
    let current_line = scope_line(scope, include_images);
    let refs_line = if s.shell.work.refs.is_empty() {
        None
    } else {
        let names: Vec<String> = s
            .shell
            .work
            .refs
            .iter()
            .take(4)
            .map(|id| match s.board.get(*id) {
                None => format!("#{id} 已删除节点"),
                Some(n) => {
                    let title = reference_name(*id, &n.title);
                    match n.kind {
                        Kind::Audio => format!("{title}（音频文字）"),
                        Kind::Video if include_images && n.roll.main().is_some() => {
                            format!("{title}（仅主候选封面）")
                        }
                        Kind::Stage3D if include_images => format!("{title}（仅片场封面）"),
                        _ => title,
                    }
                }
            })
            .collect();
        let suffix = if s.shell.work.refs.len() > names.len() {
            format!(" 等 {} 项", s.shell.work.refs.len())
        } else {
            String::new()
        };
        Some(format!("涉及：{}{suffix}", names.join("、")))
    };
    let history_line = if history.prior_messages == 0 {
        "历史：新对话，无历史消息".to_owned()
    } else {
        let mut parts = vec!["用户与助手文字"];
        if history.has_prior_ref_summaries {
            parts.push("引用摘要");
        }
        if tools_enabled && history.has_prior_tool_results && history.has_prior_proposals {
            parts.push("提案与工具结果");
        } else if tools_enabled && history.has_prior_tool_results {
            parts.push("工具结果");
        } else if history.has_prior_proposals {
            parts.push("提案摘要");
        }
        format!(
            "历史：本对话已有 {} 条消息（{}）将一并发送",
            history.prior_messages,
            parts.join("、")
        )
    };
    summary.push(current_line);
    if let Some(names) = refs_line {
        summary.push(names);
    }
    summary.push(history_line);
    summary.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::{RefScope, reference_name, scope_line};

    #[test]
    fn send_scope_counts_only_attached_images_and_posters() {
        let scope = RefScope {
            total: 3,
            image_count: 1,
            video_count: 1,
            text_count: 1,
            visual_asset_count: 2,
            ..Default::default()
        };
        let images = scope_line(scope, true);
        assert!(images.contains("3 个引用（文字信息）"));
        assert!(images.contains("附带 2 张图片/封面"));
        assert!(!images.contains("不含图片像素"));
        let text = scope_line(scope, false);
        assert!(text.contains("3 项引用文字，不含图片像素"));
        assert!(!text.contains("附带"));
    }

    #[test]
    fn send_scope_names_do_not_hide_the_camera_or_node_number() {
        assert_eq!(
            reference_name(4, "办公室 · 对话 · 预演 · 侧面近景"),
            "#4 侧面近景"
        );
        assert_eq!(reference_name(2, "办公室 · 对话 · 双人中景"), "#2 双人中景");
        assert_eq!(
            reference_name(3, "办公室 · 对话 · 双人中景 · 深度图"),
            "#3 双人中景 · 深度图"
        );
    }
}
