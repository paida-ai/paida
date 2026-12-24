//! Provider onboarding, editing, validation, plugin preview metadata, and
//! transient overlay state machine for Paida Settings.
//!
//! Pure state machine: never executes network transport, never touches the
//! filesystem, never stores secret values or raw JS plugin source, and never
//! depends on sibling features.
#![forbid(unsafe_code)]

pub mod model_draft;
pub mod state;
pub mod validation;

pub use model_draft::{
    AudioModeChoice, ModalityChoice, ModelDraft, VideoProfileDraft, format_csv_strings,
    format_csv_u32, parse_csv_durations, parse_csv_strings, parse_csv_voices, parse_opt_u32,
    parse_opt_u64, parse_opt_usize, validate_new_model_input,
};
pub use paida_kit::chat::ChatProtocol;
pub use state::{
    AUTH_HEADER_PRESETS, AuthHeaderChoice, AuthMode, CHAT_PRESETS, ChatPresetSpec, DriverChoice,
    PLUGIN_SANDBOX_PERMISSIONS, PendingAction, PluginPreview, SettingsFeatureState,
    TransientOverlay, chat_protocol_hint, chat_protocol_short_label, short_sha256,
};
pub use validation::{
    OnboardingChecklist, ValidationIssue, ValidationSeverity, build_onboarding_checklist,
    endpoint_protocol_hint, normalize_auth_header, resolved_discovery_path, safe_provider_summary,
    validate_auth_header, validate_endpoint_prefix,
};

use paida_kernel::{HostEvent, HostFeedback};

/// Incoming events dispatched through the object-safe [`SettingsHost`] boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsEvent {
    ToggleOverlay(TransientOverlay),
    CloseTransient,
    RequestSave,
    RequestRemove,
    RequestTestConnection,
    RequestFetchCatalog,
    RequestDiscoverChat(ChatProtocol),
    RequestRefreshPluginModels,
    RequestImportPluginFile { reimport: bool },
    ApplyStagedPluginPreview,
    CancelStagedPluginPreview,
    SetAuthHeader(String),
    ClearManagedError,
}

/// Host-executed effects emitted by `paida-feature-settings`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsEffect {
    SaveProvider,
    RemoveProvider,
    TestConnection,
    FetchCatalog,
    DiscoverChatModels(ChatProtocol),
    RefreshPluginModels,
    PickPluginFile { reimport: bool },
    ApplyPluginPreview,
    ClearPluginPreview,
    RejectReadOnly(&'static str),
}

/// Object-safe host boundary implemented by the desktop shell adapter.
pub trait SettingsHost: HostFeedback {
    fn settings_state(&self) -> &SettingsFeatureState;
    fn settings_state_mut(&mut self) -> &mut SettingsFeatureState;
    fn is_managed(&self) -> bool;
    fn has_active_job(&self) -> bool;
    fn on_settings_effect(&mut self, effect: SettingsEffect);
}

/// Dispatches one event through an object-safe [`SettingsHost`].
pub fn dispatch(host: &mut dyn SettingsHost, event: SettingsEvent) {
    let managed = host.is_managed();
    let busy = host.has_active_job();
    match event {
        SettingsEvent::ToggleOverlay(target) => {
            let st = host.settings_state_mut();
            if st.overlay == target {
                st.overlay = TransientOverlay::None;
            } else {
                st.overlay = target;
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::CloseTransient => {
            let _ = host.settings_state_mut().close_transient();
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::RequestSave => {
            if managed {
                host.on_settings_effect(SettingsEffect::RejectReadOnly(
                    "服务由部署配置管理，无法在桌面修改",
                ));
            } else if !busy {
                host.settings_state_mut().overlay = TransientOverlay::None;
                host.on_settings_effect(SettingsEffect::SaveProvider);
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::RequestRemove => {
            if managed {
                host.on_settings_effect(SettingsEffect::RejectReadOnly(
                    "服务由部署配置管理，无法删除",
                ));
            } else if !busy {
                host.on_settings_effect(SettingsEffect::RemoveProvider);
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::RequestTestConnection => {
            if !busy {
                host.on_settings_effect(SettingsEffect::TestConnection);
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::RequestFetchCatalog => {
            if managed {
                host.on_settings_effect(SettingsEffect::RejectReadOnly(
                    "部署配置为只读，无法拉取并合并目录",
                ));
            } else if !busy {
                host.on_settings_effect(SettingsEffect::FetchCatalog);
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::RequestDiscoverChat(protocol) => {
            if managed {
                host.on_settings_effect(SettingsEffect::RejectReadOnly(
                    "部署配置为只读，无法执行模型发现",
                ));
            } else if !busy {
                host.on_settings_effect(SettingsEffect::DiscoverChatModels(protocol));
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::RequestRefreshPluginModels => {
            if managed {
                host.on_settings_effect(SettingsEffect::RejectReadOnly(
                    "部署配置为只读，无法刷新插件模型",
                ));
            } else if !busy {
                host.on_settings_effect(SettingsEffect::RefreshPluginModels);
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::RequestImportPluginFile { reimport } => {
            if managed {
                host.on_settings_effect(SettingsEffect::RejectReadOnly(
                    "部署配置为只读，无法导入或更新插件",
                ));
            } else if !busy {
                host.on_settings_effect(SettingsEffect::PickPluginFile { reimport });
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::ApplyStagedPluginPreview => {
            if managed {
                host.on_settings_effect(SettingsEffect::RejectReadOnly(
                    "部署配置为只读，无法应用插件更新",
                ));
            } else {
                host.settings_state_mut().overlay = TransientOverlay::None;
                host.on_settings_effect(SettingsEffect::ApplyPluginPreview);
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::CancelStagedPluginPreview => {
            host.settings_state_mut().staged_plugin = None;
            host.on_settings_effect(SettingsEffect::ClearPluginPreview);
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::SetAuthHeader(header) => {
            if managed {
                host.on_settings_effect(SettingsEffect::RejectReadOnly(
                    "部署配置为只读，无法修改鉴权请求头",
                ));
            } else {
                host.settings_state_mut().auth_header_choice =
                    AuthHeaderChoice::from_header(&header);
            }
            host.emit(HostEvent::RequestRedraw);
        }
        SettingsEvent::ClearManagedError => {
            host.settings_state_mut().issues.clear();
            host.emit(HostEvent::RequestRedraw);
        }
    }
}

#[cfg(test)]
mod tests;
