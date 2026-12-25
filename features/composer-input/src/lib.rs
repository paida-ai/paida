//! Composer mode, provider/model selection, scope toggles, send availability,
//! and explicit confirmation gating behind an object-safe host boundary.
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

/// Exact external data scope confirmed by the user for optional in-thread
/// plain-text prompt suppression. Never persisted across restarts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendScope {
    pub project_key: String,
    pub thread_id: Option<u64>,
    pub service_id: String,
    pub model_id: String,
    pub catalog_rev: Option<u64>,
    pub include_images: bool,
    pub tools_enabled: bool,
    pub reasoning_level: Option<String>,
    pub ref_count: usize,
    pub image_count: usize,
}

/// Ephemeral project and thread binding used to isolate optional suppression.
/// Never carries endpoints, headers, credentials, or raw filesystem paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadContext {
    pub project_key: String,
    pub thread_id: Option<u64>,
    pub thread_service: Option<String>,
    pub thread_model: Option<String>,
}

impl ThreadContext {
    /// Returns true when the thread already belongs to a different provider or model.
    pub fn belongs_to_other_model(&self, service_id: &str, model_id: &str) -> bool {
        let svc_mismatch = self
            .thread_service
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .is_some_and(|s| s != service_id);
        let model_mismatch = self
            .thread_model
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .is_some_and(|m| m != model_id);
        svc_mismatch || model_mismatch
    }
}

/// Action performed when activating the composer's primary submit control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendAction {
    SaveNote,
    OpenConfirm,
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

impl DraftSnapshot {
    pub fn is_plain_text_only(&self) -> bool {
        self.ref_count == 0
            && self.image_ref_count == 0
            && self.audio_ref_count == 0
            && self.deleted_ref_count == 0
    }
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
    confirm_open: bool,
    suppress_draft: bool,
    acknowledged_scope: Option<SendScope>,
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
        if self.reasoning_level != level {
            self.reasoning_level = level;
            self.clear_consent();
            self.confirm_open = false;
        }
        true
    }

    pub fn picker_open(&self) -> bool {
        self.picker_open && self.has_chat_models()
    }

    pub fn confirm_open(&self) -> bool {
        self.confirm_open && self.mode == ComposerMode::Chat && self.active_model().is_some()
    }

    pub fn suppress_draft(&self) -> bool {
        self.confirm_open() && self.suppress_draft
    }

    pub fn context(&self) -> &ThreadContext {
        &self.context
    }

    pub fn thread_belongs_to_other_model(&self) -> bool {
        self.active_model().is_some_and(|m| {
            self.context
                .belongs_to_other_model(&m.service_id, &m.model_id)
        })
    }

    /// Optional prompt suppression is only offered for plain-text turns in the
    /// same thread, without references, images, tools, or provider/model drift.
    pub fn can_suppress_plain_text(&self, draft: &DraftSnapshot) -> bool {
        let Some(model) = self.active_model() else {
            return false;
        };
        self.mode == ComposerMode::Chat
            && draft.is_plain_text_only()
            && !self.include_images()
            && !self.tools_enabled()
            && !self
                .context
                .belongs_to_other_model(&model.service_id, &model.model_id)
    }

    pub fn clear_consent(&mut self) {
        self.acknowledged_scope = None;
        self.suppress_draft = false;
    }

    pub fn suspend_overlays(&mut self) {
        self.picker_open = false;
        self.confirm_open = false;
        self.suppress_draft = false;
    }

    /// Synchronizes available chat models while respecting explicit user mode choices.
    /// Defaults to `ComposerMode::Chat` as soon as at least one chat model is available.
    pub fn sync_catalog(&mut self, models: Vec<ModelChoice>, default_service_id: Option<String>) {
        if self.models != models || self.default_service_id != default_service_id {
            self.clear_consent();
            self.confirm_open = false;
        }
        self.models = models;
        self.default_service_id = default_service_id;
        if self.models.is_empty() {
            self.mode = ComposerMode::Notes;
            self.selected_service = None;
            self.selected_model = None;
            self.model_chosen_by_user = false;
            self.reasoning_level = None;
            self.include_images = false;
            self.tools_enabled = false;
            self.picker_open = false;
            self.confirm_open = false;
            self.clear_consent();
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
        self.include_images = false;
        self.tools_enabled = false;
        self.clear_consent();
        self.confirm_open = false;
    }

    /// Synchronizes catalog entries alongside an opaque revision digest so
    /// endpoint, auth header, credential, or protocol reloads clear consent.
    pub fn sync_catalog_rev(
        &mut self,
        models: Vec<ModelChoice>,
        default_service_id: Option<String>,
        rev: u64,
    ) {
        if self.catalog_rev != Some(rev) {
            self.catalog_rev = Some(rev);
            self.clear_consent();
            self.confirm_open = false;
        }
        self.sync_catalog(models, default_service_id);
    }

    /// Updates the bound project/thread context and clears suppression on any change.
    pub fn sync_context(&mut self, context: ThreadContext) {
        if self.context != context {
            if self.context.thread_id.is_some() && context.thread_id.is_none() {
                self.follow_default_model();
            }
            self.reasoning_level = None;
            self.context = context;
            self.clear_consent();
            self.confirm_open = false;
        }
    }

    /// Attaches the newly created thread ID to a just-confirmed opt-in scope
    /// after `director_send` succeeds. Clears consent if binding drifts.
    pub fn bind_sent_thread(&mut self, context: ThreadContext) {
        let same_pending_new = self.acknowledged_scope.as_ref().is_some_and(|scope| {
            scope.thread_id.is_none()
                && scope.project_key == context.project_key
                && context.thread_id.is_some()
                && !context.belongs_to_other_model(&scope.service_id, &scope.model_id)
        });
        if same_pending_new {
            if let Some(scope) = self.acknowledged_scope.as_mut() {
                scope.thread_id = context.thread_id;
            }
        } else if self.context != context {
            self.clear_consent();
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
            self.clear_consent();
        }
        self.mode = mode;
        self.user_pinned_mode = true;
        self.picker_open = false;
        self.confirm_open = false;
        true
    }

    /// Switches active provider/model and clears prior external-send consent.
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
            self.clear_consent();
            self.confirm_open = false;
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
                self.clear_consent();
                self.confirm_open = false;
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
        self.clear_consent();
        true
    }

    pub fn toggle_tools(&mut self) -> bool {
        if !self.active_model().is_some_and(|m| m.supports_tools) {
            self.tools_enabled = false;
            return false;
        }
        self.tools_enabled = !self.tools_enabled;
        self.clear_consent();
        true
    }

    pub fn current_scope(&self, draft: &DraftSnapshot) -> Option<SendScope> {
        let model = self.active_model()?;
        let include_images = self.include_images();
        Some(SendScope {
            project_key: self.context.project_key.clone(),
            thread_id: self.context.thread_id,
            service_id: model.service_id.clone(),
            model_id: model.model_id.clone(),
            catalog_rev: self.catalog_rev,
            include_images,
            tools_enabled: self.tools_enabled(),
            reasoning_level: self.reasoning_level().map(str::to_owned),
            ref_count: draft.ref_count,
            image_count: if include_images {
                draft.image_ref_count
            } else {
                0
            },
        })
    }

    pub fn needs_confirm(&self, draft: &DraftSnapshot) -> bool {
        let Some(scope) = self.current_scope(draft) else {
            return true;
        };
        if !self.can_suppress_plain_text(draft) {
            return true;
        }
        match &self.acknowledged_scope {
            None => true,
            Some(prev) => {
                prev.project_key != scope.project_key
                    || prev.thread_id != scope.thread_id
                    || prev.service_id != scope.service_id
                    || prev.model_id != scope.model_id
                    || prev.catalog_rev != scope.catalog_rev
                    || prev.include_images
                    || prev.tools_enabled
                    || prev.ref_count != 0
                    || prev.image_count != 0
            }
        }
    }

    /// Records explicit send confirmation. Suppresses subsequent prompts only
    /// when `suppress_same_scope` is explicitly opted in for a plain-text scope.
    pub fn mark_confirmed(&mut self, draft: &DraftSnapshot, suppress_same_scope: bool) {
        if suppress_same_scope && self.can_suppress_plain_text(draft) {
            self.acknowledged_scope = self.current_scope(draft);
        } else {
            self.acknowledged_scope = None;
        }
        self.confirm_open = false;
        self.suppress_draft = false;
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
        let action = if self.needs_confirm(draft) {
            SendAction::OpenConfirm
        } else {
            SendAction::SendChat
        };
        SendAvailability {
            enabled: true,
            action,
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
    ToggleSuppressPlainText(DraftSnapshot),
    Submit(DraftSnapshot),
    ConfirmSend(DraftSnapshot),
    CancelConfirm,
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
                state.confirm_open = false;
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
        ComposerEvent::ToggleSuppressPlainText(draft) => {
            if state.confirm_open() && state.can_suppress_plain_text(&draft) {
                state.suppress_draft = !state.suppress_draft;
            } else {
                state.suppress_draft = false;
            }
        }
        ComposerEvent::Submit(draft) => {
            let ready = state.availability(&draft);
            if !ready.enabled {
                if let Some(reason) = ready.reason {
                    effects.push(ComposerEffect::ShowBlocked(reason));
                }
            } else {
                match ready.action {
                    SendAction::SaveNote => effects.push(ComposerEffect::SaveNote),
                    SendAction::Stop => effects.push(ComposerEffect::StopActive),
                    SendAction::OpenConfirm => {
                        if !state.can_suppress_plain_text(&draft) {
                            state.clear_consent();
                        }
                        state.picker_open = false;
                        state.confirm_open = true;
                        state.suppress_draft = false;
                    }
                    SendAction::SendChat => {
                        if let Some(scope) = state.current_scope(&draft) {
                            effects.push(ComposerEffect::DispatchChat {
                                service_id: scope.service_id,
                                model_id: scope.model_id,
                                include_images: scope.include_images,
                                tools_enabled: scope.tools_enabled,
                                reasoning_level: scope.reasoning_level,
                            });
                        }
                    }
                }
            }
        }
        ComposerEvent::ConfirmSend(draft) => {
            if state.mode() != ComposerMode::Chat {
                state.suspend_overlays();
            } else {
                let ready = state.availability(&draft);
                if !ready.enabled || ready.action == SendAction::Stop {
                    state.suspend_overlays();
                    if let Some(reason) = ready.reason {
                        effects.push(ComposerEffect::ShowBlocked(reason));
                    }
                } else if let Some(scope) = state.current_scope(&draft) {
                    let opt_in = state.suppress_draft;
                    state.mark_confirmed(&draft, opt_in);
                    effects.push(ComposerEffect::DispatchChat {
                        service_id: scope.service_id,
                        model_id: scope.model_id,
                        include_images: scope.include_images,
                        tools_enabled: scope.tools_enabled,
                        reasoning_level: scope.reasoning_level,
                    });
                }
            }
        }
        ComposerEvent::CancelConfirm => {
            state.confirm_open = false;
            state.suppress_draft = false;
        }
    }
    host.emit(HostEvent::RequestRedraw);
    effects
}

#[cfg(test)]
mod tests;
