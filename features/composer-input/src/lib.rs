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
    pub supports_vision: bool,
    pub supports_tools: bool,
}

impl ModelChoice {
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

/// Exact external data scope confirmed by the user before sending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendScope {
    pub service_id: String,
    pub model_id: String,
    pub include_images: bool,
    pub tools_enabled: bool,
    pub image_count: usize,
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
    selected_service: Option<String>,
    selected_model: Option<String>,
    include_images: bool,
    tools_enabled: bool,
    picker_open: bool,
    confirm_open: bool,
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

    pub fn picker_open(&self) -> bool {
        self.picker_open && self.has_chat_models()
    }

    pub fn confirm_open(&self) -> bool {
        self.confirm_open && self.mode == ComposerMode::Chat && self.active_model().is_some()
    }

    pub fn suspend_overlays(&mut self) {
        self.picker_open = false;
        self.confirm_open = false;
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
            self.include_images = false;
            self.tools_enabled = false;
            self.picker_open = false;
            self.confirm_open = false;
            self.acknowledged_scope = None;
            return;
        }
        let still_valid = self.active_model().is_some();
        if !still_valid {
            let pick = self
                .default_service_id
                .as_deref()
                .and_then(|sid| self.models.iter().find(|m| m.service_id == sid))
                .unwrap_or(&self.models[0]);
            self.selected_service = Some(pick.service_id.clone());
            self.selected_model = Some(pick.model_id.clone());
            self.acknowledged_scope = None;
            self.confirm_open = false;
        }
        self.clamp_capabilities();
        if !self.user_pinned_mode {
            self.mode = ComposerMode::Chat;
        }
    }

    /// Selects a mode explicitly requested by the user.
    pub fn set_mode(&mut self, mode: ComposerMode) -> bool {
        if mode == ComposerMode::Chat && self.models.is_empty() {
            self.mode = ComposerMode::Notes;
            return false;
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
        self.selected_service = Some(found.service_id);
        self.selected_model = Some(found.model_id);
        self.picker_open = false;
        if changed {
            self.acknowledged_scope = None;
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
            self.selected_service = Some(service_id.to_owned());
            self.selected_model = Some(model_id.to_owned());
            if changed {
                self.acknowledged_scope = None;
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
        if self.include_images {
            self.acknowledged_scope = None;
        }
        true
    }

    pub fn toggle_tools(&mut self) -> bool {
        if !self.active_model().is_some_and(|m| m.supports_tools) {
            self.tools_enabled = false;
            return false;
        }
        self.tools_enabled = !self.tools_enabled;
        if self.tools_enabled {
            self.acknowledged_scope = None;
        }
        true
    }

    pub fn current_scope(&self, image_ref_count: usize) -> Option<SendScope> {
        let model = self.active_model()?;
        let include_images = self.include_images();
        Some(SendScope {
            service_id: model.service_id.clone(),
            model_id: model.model_id.clone(),
            include_images,
            tools_enabled: self.tools_enabled(),
            image_count: if include_images { image_ref_count } else { 0 },
        })
    }

    pub fn needs_confirm(&self, image_ref_count: usize) -> bool {
        let Some(scope) = self.current_scope(image_ref_count) else {
            return true;
        };
        match &self.acknowledged_scope {
            None => true,
            Some(prev) => {
                prev.service_id != scope.service_id
                    || prev.model_id != scope.model_id
                    || (scope.include_images && !prev.include_images)
                    || (scope.tools_enabled && !prev.tools_enabled)
                    || scope.image_count > prev.image_count
            }
        }
    }

    pub fn mark_confirmed(&mut self, image_ref_count: usize) {
        self.acknowledged_scope = self.current_scope(image_ref_count);
        self.confirm_open = false;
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
        if draft.audio_ref_count > 0 {
            return SendAvailability {
                enabled: false,
                action: SendAction::SendChat,
                reason: Some("暂不支持引用音频节点，请移除后再发送".into()),
            };
        }
        let action = if self.needs_confirm(draft.image_ref_count) {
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
                effects.push(ComposerEffect::ShowBlocked("当前模型未声明视觉能力".into()));
            }
        }
        ComposerEvent::ToggleTools => {
            if !state.toggle_tools() {
                effects.push(ComposerEffect::ShowBlocked("当前模型未声明工具能力".into()));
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
                        state.picker_open = false;
                        state.confirm_open = true;
                    }
                    SendAction::SendChat => {
                        if let Some(scope) = state.current_scope(draft.image_ref_count) {
                            effects.push(ComposerEffect::DispatchChat {
                                service_id: scope.service_id,
                                model_id: scope.model_id,
                                include_images: scope.include_images,
                                tools_enabled: scope.tools_enabled,
                            });
                        }
                    }
                }
            }
        }
        ComposerEvent::ConfirmSend(draft) => {
            if state.mode() != ComposerMode::Chat {
                state.confirm_open = false;
            } else {
                let mut check = draft.clone();
                check.busy = draft.busy;
                let ready = state.availability(&check);
                if !ready.enabled || ready.action == SendAction::Stop {
                    state.confirm_open = false;
                    if let Some(reason) = ready.reason {
                        effects.push(ComposerEffect::ShowBlocked(reason));
                    }
                } else if let Some(scope) = state.current_scope(draft.image_ref_count) {
                    state.mark_confirmed(draft.image_ref_count);
                    effects.push(ComposerEffect::DispatchChat {
                        service_id: scope.service_id,
                        model_id: scope.model_id,
                        include_images: scope.include_images,
                        tools_enabled: scope.tools_enabled,
                    });
                }
            }
        }
        ComposerEvent::CancelConfirm => {
            state.confirm_open = false;
        }
    }
    host.emit(HostEvent::RequestRedraw);
    effects
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHost {
        state: ComposerState,
        events: Vec<HostEvent>,
    }

    impl HostFeedback for MockHost {
        fn emit(&mut self, event: HostEvent) {
            self.events.push(event);
        }
    }

    impl ComposerHost for MockHost {
        fn composer_mut(&mut self) -> &mut ComposerState {
            &mut self.state
        }
    }

    fn models() -> Vec<ModelChoice> {
        vec![
            ModelChoice {
                service_id: "p1".into(),
                service_name: "服务一".into(),
                model_id: "m-text".into(),
                model_label: "基础文本".into(),
                supports_vision: false,
                supports_tools: false,
            },
            ModelChoice {
                service_id: "p2".into(),
                service_name: "服务二".into(),
                model_id: "m-full".into(),
                model_label: "多模态导演".into(),
                supports_vision: true,
                supports_tools: true,
            },
        ]
    }

    #[test]
    fn defaults_to_notes_when_unconfigured_and_chat_when_configured() {
        let mut host = MockHost {
            state: ComposerState::default(),
            events: Vec::new(),
        };
        assert_eq!(host.state.mode(), ComposerMode::Notes);
        let fx = step(&mut host, ComposerEvent::SetMode(ComposerMode::Chat));
        assert!(matches!(fx.as_slice(), [ComposerEffect::ShowBlocked(_)]));
        assert_eq!(host.state.mode(), ComposerMode::Notes);

        host.state.sync_catalog(models(), Some("p2".into()));
        assert_eq!(host.state.mode(), ComposerMode::Chat);
        assert_eq!(
            host.state.active_model().map(|m| m.model_id.as_str()),
            Some("m-full")
        );

        step(&mut host, ComposerEvent::SetMode(ComposerMode::Notes));
        host.state.sync_catalog(models(), Some("p2".into()));
        assert_eq!(host.state.mode(), ComposerMode::Notes);
    }

    #[test]
    fn requires_explicit_confirm_and_reconfirms_on_provider_or_scope_expansion() {
        let mut host = MockHost {
            state: ComposerState::default(),
            events: Vec::new(),
        };
        host.state.sync_catalog(models(), Some("p2".into()));
        let draft = DraftSnapshot {
            text: "润色镜头".into(),
            ref_count: 1,
            image_ref_count: 1,
            audio_ref_count: 0,
            deleted_ref_count: 0,
            busy: false,
        };

        let fx = step(&mut host, ComposerEvent::Submit(draft.clone()));
        assert!(fx.is_empty());
        assert!(host.state.confirm_open());

        let fx = step(&mut host, ComposerEvent::ConfirmSend(draft.clone()));
        assert_eq!(
            fx,
            vec![ComposerEffect::DispatchChat {
                service_id: "p2".into(),
                model_id: "m-full".into(),
                include_images: false,
                tools_enabled: false,
            }]
        );
        assert!(!host.state.confirm_open());

        // Same scope does not reopen confirm.
        let fx = step(&mut host, ComposerEvent::Submit(draft.clone()));
        assert!(matches!(
            fx.as_slice(),
            [ComposerEffect::DispatchChat { .. }]
        ));

        // Expanding to images forces re-confirmation.
        step(&mut host, ComposerEvent::ToggleImages);
        let fx = step(&mut host, ComposerEvent::Submit(draft.clone()));
        assert!(fx.is_empty());
        assert!(host.state.confirm_open());

        // Switching to text-only model clamps capabilities and clears consent.
        step(
            &mut host,
            ComposerEvent::SelectModel {
                service_id: "p1".into(),
                model_id: "m-text".into(),
            },
        );
        assert!(!host.state.include_images());
        assert!(!host.state.tools_enabled());
        assert!(host.state.needs_confirm(0));

        // Audio and deleted refs block sends in chat mode.
        let audio = DraftSnapshot {
            audio_ref_count: 1,
            ..draft
        };
        let blocked = host.state.availability(&audio);
        assert!(!blocked.enabled);
        assert!(blocked.reason.is_some());
    }
}
