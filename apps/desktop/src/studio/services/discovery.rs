//! Thin desktop adapter bridging `paida-generation` / `paida-kit` with the
//! decoupled `paida-feature-connect` and `paida-feature-settings` crates.
//!
//! Credentials remain strictly in memory (`Zeroizing<String>`) during temporary
//! discovery probes and are never written to summaries, logs, or feature state.
use super::form::{Auth, Field, Form};
use paida_feature_connect::{
    ConnectEffect, ConnectEvent, ConnectHost, ConnectState, DirectoryEntry, DiscoverySource,
    PickerCapability, PickerModality, PickerModel, PickerProvider, QuoteState, VideoCascade,
    VideoProfileView,
};
use paida_feature_settings::{
    DriverChoice, PluginPreview, SettingsEffect, SettingsEvent, SettingsFeatureState, SettingsHost,
};
use paida_generation::{
    AudioControl, Capability, Catalogue, Driver, MAX_PLUGIN_SOURCE_BYTES, ModelEntry,
    ModelModality, ModelSource, Profile, TextModel, chat::ChatProtocol, install_plugin,
    plugin_models, provider_quote,
};
use paida_kernel::{HostEvent, HostFeedback};
use paida_kit::{ProviderEndpoint, chat::DiscoveredModel};
use serde_json::json;
use std::{fs, path::Path, sync::atomic::AtomicBool};
use zeroize::Zeroizing;

pub(super) fn to_driver_choice(driver: Driver) -> DriverChoice {
    match driver {
        Driver::Openai => DriverChoice::Openai,
        Driver::Custom => DriverChoice::Custom,
        Driver::Comfyui => DriverChoice::Comfyui,
        Driver::Tela => DriverChoice::Tela,
        Driver::Plugin => DriverChoice::Plugin,
    }
}

pub(super) fn to_picker_modality(modality: ModelModality) -> PickerModality {
    match modality {
        ModelModality::Text => PickerModality::Text,
        ModelModality::Audio => PickerModality::Audio,
        ModelModality::Image => PickerModality::Image,
        ModelModality::Video => PickerModality::Video,
    }
}

pub(super) fn to_picker_capability(cap: Capability) -> PickerCapability {
    match cap {
        Capability::Chat => PickerCapability::Chat,
        Capability::Speech => PickerCapability::Speech,
        Capability::Music => PickerCapability::Music,
        Capability::SoundEffect => PickerCapability::SoundEffect,
        Capability::Image => PickerCapability::Image,
        Capability::Edit => PickerCapability::Edit,
        Capability::Inpaint => PickerCapability::Inpaint,
        Capability::Panorama => PickerCapability::Panorama,
        Capability::Video => PickerCapability::Video,
        Capability::ImageToVideo => PickerCapability::ImageToVideo,
        Capability::FirstLastFrame => PickerCapability::FirstLastFrame,
        Capability::ReferenceToVideo => PickerCapability::ReferenceToVideo,
    }
}

pub(super) fn project_model(m: &ModelEntry) -> PickerModel {
    PickerModel {
        id: m.id.clone(),
        label: m.label.clone(),
        modality: to_picker_modality(m.modality),
        capabilities: m
            .capabilities
            .iter()
            .copied()
            .map(to_picker_capability)
            .collect(),
        protocol: m.text_model.as_ref().map(|t| t.protocol),
        tags: m.chip_tags(),
        unlisted: m.unlisted,
    }
}

pub(super) fn project_provider(profile: &Profile) -> PickerProvider {
    PickerProvider {
        id: profile.id.clone(),
        name: profile.name.clone(),
        driver_label: profile.driver.label().to_owned(),
        enabled: profile.enabled,
        is_plugin: profile.driver == Driver::Plugin,
        models: profile
            .effective_models()
            .iter()
            .map(project_model)
            .collect(),
    }
}

pub(super) fn project_providers(reg: &Catalogue) -> Vec<PickerProvider> {
    reg.profiles().iter().map(project_provider).collect()
}

pub(super) fn project_video_cascade(model: &ModelEntry) -> VideoCascade {
    VideoCascade {
        profiles: model
            .video_profiles
            .iter()
            .map(|vp| VideoProfileView {
                seconds: vp.seconds,
                resolution: vp.resolution.clone(),
                aspect_ratios: vp.aspect_ratios.clone(),
            })
            .collect(),
        fallback_durations: model.durations.clone(),
        fallback_resolutions: model.resolutions.clone(),
        fallback_ratios: model.aspect_ratios.clone(),
        supports_audio_toggle: model.audio_control == AudioControl::Toggle,
    }
}

/// Projects `paida_kit::chat::DiscoveredModel` entries without inventing media capabilities.
pub(super) fn project_chat_discovery(
    existing: &[ModelEntry],
    discovered: Vec<DiscoveredModel>,
    protocol: ChatProtocol,
) -> (Vec<DirectoryEntry>, Vec<ModelEntry>) {
    let mut rows = Vec::with_capacity(discovered.len());
    let mut candidates = Vec::with_capacity(discovered.len());
    for model in discovered {
        let prev = existing.iter().find(|m| m.id == model.id);
        let already_configured = prev.is_some();
        let manual_override = prev.is_some_and(|m| m.source == ModelSource::Manual);
        let entry = ModelEntry {
            id: model.id.clone(),
            label: model.label.clone(),
            enabled: true,
            modality: ModelModality::Text,
            source: ModelSource::Catalog,
            capabilities: vec![Capability::Chat],
            audio_control: AudioControl::Unknown,
            aspect_ratios: vec![],
            resolutions: vec![],
            image_profiles: vec![],
            edit_profiles: vec![],
            durations: vec![],
            max_input_images: None,
            max_input_videos: None,
            unlisted: false,
            text_model: Some(TextModel {
                protocol,
                supports_vision: model.supports_vision.unwrap_or(false),
                supports_tools: model.supports_tools.unwrap_or(false),
                context_window: model.context_window,
                max_output_tokens: model
                    .max_output_tokens
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|&n| n > 0),
            }),
            voices: vec![],
            video_profiles: vec![],
        };
        rows.push(DirectoryEntry::from_chat_model(
            model,
            protocol,
            already_configured,
            manual_override,
        ));
        candidates.push(entry);
    }
    (rows, candidates)
}

/// Projects typed `ModelEntry` rows returned by `plugin_models` into discovery preview rows.
pub(super) fn project_plugin_discovery(
    existing: &[ModelEntry],
    discovered: &[ModelEntry],
) -> Vec<DirectoryEntry> {
    discovered
        .iter()
        .map(|model| {
            let prev = existing.iter().find(|m| m.id == model.id);
            DirectoryEntry {
                id: model.id.clone(),
                label: model.label.clone(),
                modality: Some(to_picker_modality(model.modality)),
                has_explicit_capabilities: !model.capabilities.is_empty(),
                supports_vision: model.text_model.as_ref().map(|t| t.supports_vision),
                supports_tools: model.text_model.as_ref().map(|t| t.supports_tools),
                context_window: model.text_model.as_ref().and_then(|t| t.context_window),
                max_output_tokens: model
                    .text_model
                    .as_ref()
                    .and_then(|t| t.max_output_tokens.map(u64::from)),
                protocol: model.text_model.as_ref().map(|t| t.protocol),
                tags: model.chip_tags(),
                already_configured: prev.is_some(),
                manual_override: prev.is_some_and(|m| m.source == ModelSource::Manual),
                unlisted: model.unlisted,
                owned_by: None,
            }
        })
        .collect()
}

/// In-memory `ProviderEndpoint` supplying temporary operator credentials to
/// `paida_kit::chat::models` without persisting keys to disk or Keychain.
struct TemporaryChatEndpoint<'a> {
    profile: &'a Profile,
    temp_key: Option<Zeroizing<String>>,
}

impl ProviderEndpoint for TemporaryChatEndpoint<'_> {
    fn enabled(&self) -> bool {
        self.profile.enabled
    }

    fn base_url(&self) -> &str {
        &self.profile.base_url
    }

    fn auth_header(&self) -> &str {
        &self.profile.auth_header
    }

    fn timeout_seconds(&self) -> u64 {
        self.profile.timeout_seconds
    }

    fn read_secret(&self) -> Result<Option<Zeroizing<String>>, String> {
        if let Some(ref key) = self.temp_key {
            return Ok(Some(Zeroizing::new(key.as_str().to_owned())));
        }
        <Profile as ProviderEndpoint>::read_secret(self.profile)
    }
}

pub(super) fn discover_chat_models(
    profile: &Profile,
    protocol: ChatProtocol,
    temporary_key: Option<&str>,
) -> Result<Vec<DiscoveredModel>, String> {
    let stop = AtomicBool::new(false);
    let endpoint = TemporaryChatEndpoint {
        profile,
        temp_key: temporary_key.map(|k| Zeroizing::new(k.to_owned())),
    };
    paida_kit::chat::models(&endpoint, protocol, &stop)
}

pub(super) fn refresh_plugin_models(
    profile: &Profile,
    temporary_key: Option<&str>,
) -> Result<Vec<ModelEntry>, String> {
    let stop = AtomicBool::new(false);
    plugin_models(profile, temporary_key, &stop)
}

/// Reads a bounded local JS plugin file and parses/validates it in-memory via
/// `paida_generation::install_plugin(source, stable_id)` without network access.
pub(super) fn import_plugin_file(
    path: &Path,
    profile_id: String,
    previous_sha256: Option<String>,
    is_reimport: bool,
) -> Result<(Profile, PluginPreview), String> {
    let md = fs::metadata(path).map_err(|_| "无法读取所选插件文件")?;
    if !md.is_file() || md.len() > MAX_PLUGIN_SOURCE_BYTES as u64 {
        return Err("插件文件必须是 128 KiB 以内的普通 JS 文件".into());
    }
    let source = fs::read_to_string(path).map_err(|_| "插件文件需为有效的 UTF-8 文本")?;
    let profile = install_plugin(source, profile_id.clone())?;
    let sha256 = profile
        .plugin
        .as_ref()
        .map(|p| p.sha256.clone())
        .ok_or("插件缺少 SHA-256 摘要")?;
    let preview = PluginPreview {
        profile_id,
        name: profile.name.clone(),
        sha256,
        model_count: profile.models.len(),
        previous_sha256,
        is_reimport,
    };
    Ok((profile, preview))
}

/// Evaluates metadata-only quote for `Driver::Plugin`, strictly keeping
/// `Unknown` distinct from `Free`. Non-plugin providers return `NotApplicable`.
pub(super) fn evaluate_quote(
    profile: &Profile,
    model_id: &str,
    capability: Capability,
    aspect_ratio: Option<&str>,
    resolution: Option<&str>,
    seconds: Option<u32>,
    generate_audio: Option<bool>,
    image_count: usize,
) -> QuoteState {
    if profile.driver != Driver::Plugin {
        return QuoteState::NotApplicable;
    }
    let mut selection = serde_json::Map::new();
    selection.insert("model".into(), json!(model_id));
    selection.insert("capability".into(), json!(capability));
    if let Some(ar) = aspect_ratio.filter(|s| !s.trim().is_empty()) {
        selection.insert("aspect_ratio".into(), json!(ar));
    }
    if let Some(res) = resolution.filter(|s| !s.trim().is_empty()) {
        selection.insert("resolution".into(), json!(res));
    }
    if let Some(secs) = seconds {
        selection.insert("seconds".into(), json!(secs));
    }
    if let Some(ga) = generate_audio {
        selection.insert("generate_audio".into(), json!(ga));
    }
    if image_count > 0 {
        selection.insert("image_count".into(), json!(image_count));
    }
    let stop = AtomicBool::new(false);
    match provider_quote(profile, &serde_json::Value::Object(selection), &stop) {
        Ok(Some(q)) => QuoteState::from_estimate(Some((q.amount, q.unit, q.detail))),
        Ok(None) => QuoteState::Unknown,
        Err(err) => QuoteState::Error(err),
    }
}

pub(super) fn apply_settings_event(
    state: &mut SettingsFeatureState,
    managed: bool,
    busy: bool,
    event: SettingsEvent,
) -> (Vec<SettingsEffect>, bool) {
    struct Adapter<'a> {
        state: &'a mut SettingsFeatureState,
        managed: bool,
        busy: bool,
        effects: Vec<SettingsEffect>,
        redraw: bool,
    }
    impl HostFeedback for Adapter<'_> {
        fn emit(&mut self, event: HostEvent) {
            if matches!(event, HostEvent::RequestRedraw) {
                self.redraw = true;
            }
        }
    }
    impl SettingsHost for Adapter<'_> {
        fn settings_state(&self) -> &SettingsFeatureState {
            self.state
        }
        fn settings_state_mut(&mut self) -> &mut SettingsFeatureState {
            self.state
        }
        fn is_managed(&self) -> bool {
            self.managed
        }
        fn has_active_job(&self) -> bool {
            self.busy
        }
        fn on_settings_effect(&mut self, effect: SettingsEffect) {
            self.effects.push(effect);
        }
    }
    let mut adapter = Adapter {
        state,
        managed,
        busy,
        effects: Vec::new(),
        redraw: false,
    };
    paida_feature_settings::dispatch(&mut adapter, event);
    (adapter.effects, adapter.redraw)
}

pub(super) fn apply_connect_event(
    state: &mut ConnectState,
    providers: &[PickerProvider],
    event: ConnectEvent,
) -> (Vec<ConnectEffect>, bool) {
    struct Adapter<'a> {
        state: &'a mut ConnectState,
        providers: &'a [PickerProvider],
        effects: Vec<ConnectEffect>,
        redraw: bool,
    }
    impl HostFeedback for Adapter<'_> {
        fn emit(&mut self, event: HostEvent) {
            if matches!(event, HostEvent::RequestRedraw) {
                self.redraw = true;
            }
        }
    }
    impl ConnectHost for Adapter<'_> {
        fn connect_state(&self) -> &ConnectState {
            self.state
        }
        fn connect_state_mut(&mut self) -> &mut ConnectState {
            self.state
        }
        fn providers(&self) -> &[PickerProvider] {
            self.providers
        }
        fn on_connect_effect(&mut self, effect: ConnectEffect) {
            self.effects.push(effect);
        }
    }
    let mut adapter = Adapter {
        state,
        providers,
        effects: Vec::new(),
        redraw: false,
    };
    paida_feature_connect::dispatch(&mut adapter, event);
    (adapter.effects, adapter.redraw)
}

pub(super) fn discovery_source_for_chat(protocol: ChatProtocol) -> DiscoverySource {
    DiscoverySource::ChatModels(protocol)
}

/// Infer default modality and chat protocol when importing catalog models or
/// creating a new model for a profile.
pub(super) fn infer_default_modality_and_protocol(
    profile: &Profile,
    preferred_protocol: Option<ChatProtocol>,
) -> (ModelModality, ChatProtocol) {
    let preset_proto = profile.preset_id.as_deref().and_then(|pid| {
        paida_feature_settings::CHAT_PRESETS
            .iter()
            .find(|p| p.id == pid)
            .map(|p| p.protocol)
    });
    let existing_text_proto = profile
        .models
        .iter()
        .find_map(|m| m.text_model.as_ref().map(|t| t.protocol));
    let chat_only_cap = !profile.capabilities.is_empty()
        && profile.capabilities.iter().all(|c| *c == Capability::Chat);
    if preset_proto.is_some() || existing_text_proto.is_some() || chat_only_cap {
        let proto = preferred_protocol
            .or(existing_text_proto)
            .or(preset_proto)
            .or_else(|| {
                profile
                    .auth_header
                    .eq_ignore_ascii_case("x-api-key")
                    .then_some(ChatProtocol::AnthropicMessages)
            })
            .unwrap_or(ChatProtocol::ChatCompletions);
        return (ModelModality::Text, proto);
    }
    if !profile.capabilities.is_empty() && profile.capabilities.iter().all(|c| c.video()) {
        return (ModelModality::Video, ChatProtocol::ChatCompletions);
    }
    if !profile.capabilities.is_empty() && profile.capabilities.iter().all(|c| c.audio()) {
        return (ModelModality::Audio, ChatProtocol::ChatCompletions);
    }
    (ModelModality::Image, ChatProtocol::ChatCompletions)
}

pub(super) fn auth_mode_from_form(auth: Auth) -> paida_feature_settings::AuthMode {
    match auth {
        Auth::None => paida_feature_settings::AuthMode::None,
        Auth::Password => paida_feature_settings::AuthMode::Password,
        Auth::Environment => paida_feature_settings::AuthMode::Environment,
        Auth::File => paida_feature_settings::AuthMode::File,
    }
}

pub(super) fn form_has_credential(form: &Form) -> bool {
    match form.auth {
        Auth::None => true,
        Auth::Password => {
            !form.password.is_empty()
                || matches!(
                    form.profile.credential,
                    Some(paida_generation::Credential::Keychain(_))
                )
        }
        Auth::Environment | Auth::File => !form.value(Field::Key).is_empty(),
    }
}
