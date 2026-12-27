//! Composer mode, provider/model selection, scope toggles, send availability,
//! and single-action dispatch behind an object-safe host boundary.
#![forbid(unsafe_code)]

use paida_kernel::{HostEvent, HostFeedback};

/// Explicit interaction mode inside the Director floating panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComposerMode {
    #[default]
    Notes,
    Chat,
}

/// Sanitized metadata describing one selectable text chat model.
/// Never carries endpoints, headers, credentials, or plugin code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelChoice {
    pub service_id: String,
    pub service_name: String,
    pub model_id: String,
    pub model_label: String,
    pub provider_default: bool,
    pub supports_vision: bool,
    pub supports_tools: bool,
    pub reasoning_levels: Vec<String>,
}

impl ModelChoice {
    /// Choose the declared model inside the default provider. Keep catalog
    /// order intact for both the canvas picker and the director.
    pub fn preferred_index(models: &[Self], service_id: Option<&str>) -> Option<usize> {
        let first = service_id
            .and_then(|sid| models.iter().position(|m| m.service_id == sid))
            .unwrap_or(0);
        let service = &models.get(first)?.service_id;
        Some(
            models
                .iter()
                .position(|m| &m.service_id == service && m.provider_default)
                .unwrap_or(first),
        )
    }

    pub fn matches(&self, service_id: &str, model_id: &str) -> bool {
        self.service_id == service_id && self.model_id == model_id
    }

    pub fn display_service(&self) -> &str {
        if self.service_name.trim().is_empty() {
            &self.service_id
        } else {
            &self.service_name
        }
    }

    pub fn display_model(&self) -> &str {
        if self.model_label.trim().is_empty() {
            &self.model_id
        } else {
            &self.model_label
        }
    }
}

/// Project and thread binding for model and attachment preferences.
/// Never carries endpoints, headers, credentials, or raw filesystem paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadContext {
    pub project_key: String,
    pub thread_id: Option<u64>,
    pub thread_service: Option<String>,
    pub thread_model: Option<String>,
}

/// Action performed when activating the composer's primary submit control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendAction {
    SaveNote,
    SendChat,
    Stop,
}

/// Evaluated availability of the composer's primary button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendAvailability {
    pub enabled: bool,
    pub action: SendAction,
    pub reason: Option<String>,
}

/// Per-tab snapshot of inputs relevant to computing send readiness.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DraftSnapshot {
    pub text: String,
    pub ref_count: usize,
    pub image_ref_count: usize,
    /// Audio references are permitted as safe text metadata only (no audio bytes or paths).
    pub audio_ref_count: usize,
    pub deleted_ref_count: usize,
    pub busy: bool,
}

/// Per-tab composer state stored in `paida_kernel::StateSlots`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComposerState {
    mode: ComposerMode,
    user_pinned_mode: bool,
    models: Vec<ModelChoice>,
    default_service_id: Option<String>,
    catalog_rev: Option<u64>,
    context: ThreadContext,
    selected_service: Option<String>,
    selected_model: Option<String>,
    model_chosen_by_user: bool,
    include_images: bool,
    tools_enabled: bool,
    reasoning_level: Option<String>,
    picker_open: bool,
}

impl ComposerState {
    pub fn mode(&self) -> ComposerMode {
        self.mode
    }

    pub fn has_chat_models(&self) -> bool {
        !self.models.is_empty()
    }

    pub fn models(&self) -> &[ModelChoice] {
        &self.models
    }

    pub fn active_model(&self) -> Option<&ModelChoice> {
        let sid = self.selected_service.as_deref()?;
        let mid = self.selected_model.as_deref()?;
        self.models.iter().find(|m| m.matches(sid, mid))
    }

    pub fn include_images(&self) -> bool {
        self.active_model().is_some_and(|m| m.supports_vision) && self.include_images
    }

    pub fn tools_enabled(&self) -> bool {
        self.active_model().is_some_and(|m| m.supports_tools) && self.tools_enabled
    }

    pub fn reasoning_level(&self) -> Option<&str> {
        self.reasoning_level.as_deref().filter(|name| {
            self.active_model()
                .is_some_and(|m| m.reasoning_levels.iter().any(|v| v == name))
        })
    }

    pub fn choose_reasoning(&mut self, level: Option<String>) -> bool {
        let Some(model) = self.active_model() else {
            return false;
        };
        if level
            .as_ref()
            .is_some_and(|v| !model.reasoning_levels.contains(v))
        {
            return false;
        }
        self.reasoning_level = level;
        true
    }

    pub fn picker_open(&self) -> bool {
        self.picker_open && self.has_chat_models()
    }

    fn reset_external_options(&mut self) {
        self.include_images = false;
        self.tools_enabled = false;
    }

    pub fn suspend_overlays(&mut self) {
        self.picker_open = false;
    }

    /// Synchronizes available chat models while respecting explicit user mode choices.
    /// Defaults to `ComposerMode::Chat` as soon as at least one chat model is available.
    pub fn sync_catalog(&mut self, models: Vec<ModelChoice>, default_service_id: Option<String>) {
        self.models = models;
        self.default_service_id = default_service_id;
        if self.models.is_empty() {
            self.mode = ComposerMode::Notes;
            self.selected_service = None;
            self.selected_model = None;
            self.model_chosen_by_user = false;
            self.reasoning_level = None;
            self.reset_external_options();
            self.picker_open = false;
            return;
        }
        if self.active_model().is_none()
            || (self.context.thread_id.is_none() && !self.model_chosen_by_user)
        {
            self.follow_default_model();
        }
        self.clamp_capabilities();
        if !self.user_pinned_mode {
            self.mode = ComposerMode::Chat;
        }
    }

    /// A provider change may supply a new default without removing the old
    /// model. Only follow it in an unbound composer with no explicit choice.
    fn follow_default_model(&mut self) {
        self.model_chosen_by_user = false;
        let Some(index) =
            ModelChoice::preferred_index(&self.models, self.default_service_id.as_deref())
        else {
            return;
        };
        let pick = &self.models[index];
        if self.active_model() == Some(pick) {
            return;
        }
        self.selected_service = Some(pick.service_id.clone());
        self.selected_model = Some(pick.model_id.clone());
        self.reasoning_level = None;
        self.reset_external_options();
    }

    /// Synchronizes catalog entries alongside an opaque revision digest so
    /// endpoint, credential or protocol changes cannot silently reuse prior media choices.
    pub fn sync_catalog_rev(
        &mut self,
        models: Vec<ModelChoice>,
        default_service_id: Option<String>,
        rev: u64,
    ) {
        if self.catalog_rev != Some(rev) {
            self.catalog_rev = Some(rev);
            self.reset_external_options();
        }
        self.sync_catalog(models, default_service_id);
    }

    /// A different conversation starts with media and tools turned off.
    pub fn sync_context(&mut self, context: ThreadContext) {
        if self.context != context {
            if self.context.thread_id.is_some() && context.thread_id.is_none() {
                self.follow_default_model();
            }
            self.reasoning_level = None;
            self.context = context;
            self.reset_external_options();
        }
    }

    /// Sending the first turn binds its thread without changing the chosen options.
    pub fn bind_sent_thread(&mut self, context: ThreadContext) {
        if context.project_key != self.context.project_key
            || (self.context.thread_id.is_some() && self.context.thread_id != context.thread_id)
            || self.selected_service != context.thread_service
            || self.selected_model != context.thread_model
        {
            self.reset_external_options();
        }
        self.context = context;
    }

    /// Selects a mode explicitly requested by the user.
    pub fn set_mode(&mut self, mode: ComposerMode) -> bool {
        if mode == ComposerMode::Chat && self.models.is_empty() {
            self.mode = ComposerMode::Notes;
            return false;
        }
        if self.mode != mode {
            self.reset_external_options();
        }
        self.mode = mode;
        self.user_pinned_mode = true;
        self.picker_open = false;
        true
    }

    /// Start with text only when switching to another provider or model.
    pub fn select_model(&mut self, service_id: &str, model_id: &str) -> bool {
        let Some(found) = self
            .models
            .iter()
            .find(|m| m.matches(service_id, model_id))
            .cloned()
        else {
            return false;
        };
        let changed = self.selected_service.as_deref() != Some(&found.service_id)
            || self.selected_model.as_deref() != Some(&found.model_id);
        self.model_chosen_by_user = true;
        self.selected_service = Some(found.service_id);
        self.selected_model = Some(found.model_id);
        self.picker_open = false;
        if changed {
            self.reasoning_level = None;
            self.reset_external_options();
        }
        self.clamp_capabilities();
        true
    }

    /// Aligns model selection with a reopened thread if that model is available.
    pub fn adopt_thread_model(&mut self, service_id: &str, model_id: &str) {
        if self.models.iter().any(|m| m.matches(service_id, model_id)) {
            let changed = self.selected_service.as_deref() != Some(service_id)
                || self.selected_model.as_deref() != Some(model_id);
            self.model_chosen_by_user = false;
            self.selected_service = Some(service_id.to_owned());
            self.selected_model = Some(model_id.to_owned());
            if changed {
                self.reasoning_level = None;
                self.reset_external_options();
            }
            self.clamp_capabilities();
        }
    }

    pub fn toggle_images(&mut self) -> bool {
        if !self.active_model().is_some_and(|m| m.supports_vision) {
            self.include_images = false;
            return false;
        }
        self.include_images = !self.include_images;
        true
    }

    pub fn toggle_tools(&mut self) -> bool {
        if !self.active_model().is_some_and(|m| m.supports_tools) {
            self.tools_enabled = false;
            return false;
        }
        self.tools_enabled = !self.tools_enabled;
        true
    }

    pub fn availability(&self, draft: &DraftSnapshot) -> SendAvailability {
        if self.mode == ComposerMode::Chat && draft.busy {
            return SendAvailability {
                enabled: true,
                action: SendAction::Stop,
                reason: None,
            };
        }
        if draft.text.trim().is_empty() {
            return SendAvailability {
                enabled: false,
                action: if self.mode == ComposerMode::Chat {
                    SendAction::SendChat
                } else {
                    SendAction::SaveNote
                },
                reason: Some(if self.mode == ComposerMode::Chat {
                    "请输入导演对话内容".into()
                } else {
                    "请输入手记内容".into()
                }),
            };
        }
        if draft.deleted_ref_count > 0 {
            return SendAvailability {
                enabled: false,
                action: if self.mode == ComposerMode::Chat {
                    SendAction::SendChat
                } else {
                    SendAction::SaveNote
                },
                reason: Some("引用的节点已删除，请先移除失效引用".into()),
            };
        }
        if self.mode == ComposerMode::Notes {
            return SendAvailability {
                enabled: true,
                action: SendAction::SaveNote,
                reason: None,
            };
        }
        if self.active_model().is_none() {
            return SendAvailability {
                enabled: false,
                action: SendAction::SendChat,
                reason: Some("请先选择可用的对话模型".into()),
            };
        }
        SendAvailability {
            enabled: true,
            action: SendAction::SendChat,
            reason: None,
        }
    }

    fn clamp_capabilities(&mut self) {
        if self.reasoning_level().is_none() {
            self.reasoning_level = None;
        }
        let Some((supports_vision, supports_tools)) = self
            .active_model()
            .map(|m| (m.supports_vision, m.supports_tools))
        else {
            self.include_images = false;
            self.tools_enabled = false;
            return;
        };
        if !supports_vision {
            self.include_images = false;
        }
        if !supports_tools {
            self.tools_enabled = false;
        }
    }
}

/// Inputs routed into the composer state machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerEvent {
    SetMode(ComposerMode),
    TogglePicker,
    ClosePicker,
    SelectModel {
        service_id: String,
        model_id: String,
    },
    ToggleImages,
    ToggleTools,
    ChooseReasoning(Option<String>),
    Submit(DraftSnapshot),
    Stop,
}

/// Effects returned to the shell adapter without touching services directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComposerEffect {
    SaveNote,
    DispatchChat {
        service_id: String,
        model_id: String,
        include_images: bool,
        tools_enabled: bool,
        reasoning_level: Option<String>,
    },
    StopActive,
    ShowBlocked(String),
}

/// Object-safe host trait implemented by the desktop shell adapter.
pub trait ComposerHost: HostFeedback {
    fn composer_mut(&mut self) -> &mut ComposerState;
}

/// Advances the composer state machine through an object-safe [`ComposerHost`].
pub fn step(host: &mut dyn ComposerHost, event: ComposerEvent) -> Vec<ComposerEffect> {
    let mut effects = Vec::new();
    let state = host.composer_mut();
    match event {
        ComposerEvent::SetMode(mode) => {
            if !state.set_mode(mode) {
                effects.push(ComposerEffect::ShowBlocked("尚未配置对话模型".into()));
            }
        }
        ComposerEvent::TogglePicker => {
            if state.has_chat_models() {
                state.picker_open = !state.picker_open;
            }
        }
        ComposerEvent::ClosePicker => {
            state.picker_open = false;
        }
        ComposerEvent::SelectModel {
            service_id,
            model_id,
        } => {
            state.select_model(&service_id, &model_id);
        }
        ComposerEvent::ToggleImages => {
            if !state.toggle_images() {
                effects.push(ComposerEffect::ShowBlocked("当前模型不支持读取图片".into()));
            }
        }
        ComposerEvent::ChooseReasoning(level) => {
            if !state.choose_reasoning(level) {
                effects.push(ComposerEffect::ShowBlocked(
                    "当前模型不支持这个推理等级".into(),
                ));
            }
        }
        ComposerEvent::ToggleTools => {
            if !state.toggle_tools() {
                effects.push(ComposerEffect::ShowBlocked("当前模型不支持修改建议".into()));
            }
        }
        ComposerEvent::Stop => effects.push(ComposerEffect::StopActive),
        ComposerEvent::Submit(draft) => {
            let ready = state.availability(&draft);
            if !ready.enabled {
                if let Some(reason) = ready.reason {
                    effects.push(ComposerEffect::ShowBlocked(reason));
                }
            } else {
                match ready.action {
                    SendAction::SaveNote => effects.push(ComposerEffect::SaveNote),
                    // Only a press on the stop control can interrupt a turn.
                    // A second submit shortcut while streaming is a no-op.
                    SendAction::Stop => {}
                    SendAction::SendChat => {
                        state.suspend_overlays();
                        if let Some(model) = state.active_model() {
                            effects.push(ComposerEffect::DispatchChat {
                                service_id: model.service_id.clone(),
                                model_id: model.model_id.clone(),
                                include_images: state.include_images(),
                                tools_enabled: state.tools_enabled(),
                                reasoning_level: state.reasoning_level().map(str::to_owned),
                            });
                        }
                    }
                }
            }
        }
    }
    host.emit(HostEvent::RequestRedraw);
    effects
}

#[cfg(test)]
mod tests;
