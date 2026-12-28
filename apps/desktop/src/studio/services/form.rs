//! Form state and conservative model/plugin draft helpers for provider Settings.
use super::settings::fingerprint::derive_blank_name;
use super::settings::state::{CatalogModalState, ModelModalState};
use paida_feature_connect::{ConnectState, DirectoryEntry, DiscoverySource};
use paida_feature_settings::{
    AuthHeaderChoice, CHAT_PRESETS, PluginPreview, SettingsFeatureState, normalize_auth_header,
    validate_auth_header,
};
use paida_generation::{
    Capability, CatalogModel, Credential, CredentialStatus, Dimensions, Driver, HttpMapping,
    ModelEntry, ModelModality, ModelSource, Profile, ProviderKind, Workflow, apply_preset,
    chat::ChatProtocol,
};
use rune::{SecretInput, TextEdit};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub(super) enum Field {
    Name,
    Model,
    Address,
    AuthHeader,
    Key,
    Url,
    Body,
    Result,
    Base64,
    Poll,
    Output,
    Prompt,
    Image,
    Mask,
    Seed,
    Width,
    Height,
    Seconds,
    Origins,
    Extra,
    Limit,
    Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio::services) enum ApiFormat {
    OpenaiChat,
    OpenaiResponses,
    AnthropicMessages,
    OpenaiMedia,
    Custom,
    Comfyui,
    Tela,
    Plugin,
}

impl ApiFormat {
    pub const TEXT_ALL: [Self; 3] = [
        Self::OpenaiChat,
        Self::OpenaiResponses,
        Self::AnthropicMessages,
    ];

    pub const MEDIA_ALL: [Self; 5] = [
        Self::OpenaiMedia,
        Self::Custom,
        Self::Comfyui,
        Self::Tela,
        Self::Plugin,
    ];

    pub const fn options_for(kind: ProviderKind) -> &'static [Self] {
        match kind {
            ProviderKind::Text => &Self::TEXT_ALL,
            ProviderKind::Media => &Self::MEDIA_ALL,
        }
    }

    pub fn from_profile(p: &Profile) -> Self {
        Self::from_profile_in(p, p.effective_kind())
    }

    pub fn from_profile_in(p: &Profile, kind: ProviderKind) -> Self {
        match kind {
            ProviderKind::Text => match p.effective_chat_protocol() {
                ChatProtocol::ChatCompletions => Self::OpenaiChat,
                ChatProtocol::Responses => Self::OpenaiResponses,
                ChatProtocol::AnthropicMessages => Self::AnthropicMessages,
            },
            ProviderKind::Media => match p.driver {
                Driver::Openai => Self::OpenaiMedia,
                Driver::Custom => Self::Custom,
                Driver::Comfyui => Self::Comfyui,
                Driver::Tela => Self::Tela,
                Driver::Plugin => Self::Plugin,
            },
        }
    }

    pub const fn driver(self) -> Driver {
        match self {
            Self::OpenaiChat
            | Self::OpenaiResponses
            | Self::AnthropicMessages
            | Self::OpenaiMedia => Driver::Openai,
            Self::Custom => Driver::Custom,
            Self::Comfyui => Driver::Comfyui,
            Self::Tela => Driver::Tela,
            Self::Plugin => Driver::Plugin,
        }
    }

    pub const fn chat_protocol(self) -> Option<ChatProtocol> {
        match self {
            Self::OpenaiChat => Some(ChatProtocol::ChatCompletions),
            Self::OpenaiResponses => Some(ChatProtocol::Responses),
            Self::AnthropicMessages => Some(ChatProtocol::AnthropicMessages),
            Self::OpenaiMedia | Self::Custom | Self::Comfyui | Self::Tela | Self::Plugin => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenaiChat => "OpenAI Chat Completions (/chat/completions)",
            Self::OpenaiResponses => "OpenAI Responses (/responses)",
            Self::AnthropicMessages => "Anthropic Messages (/v1/messages)",
            Self::OpenaiMedia => "OpenAI 媒体兼容",
            Self::Custom => "自定义 HTTP",
            Self::Comfyui => "ComfyUI",
            Self::Tela => "Tela 服务",
            Self::Plugin => "受限 JS 插件",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::OpenaiChat => "兼容 OpenAI /chat/completions 对话接口",
            Self::OpenaiResponses => "兼容 OpenAI /responses 对话接口",
            Self::AnthropicMessages => "Anthropic /v1/messages 接口，默认使用 x-api-key 请求头",
            Self::OpenaiMedia => "兼容 OpenAI /v1/images、/v1/videos 与 /v1/audio 接口",
            Self::Custom => "自定义提交路径、轮询与 JSON 映射",
            Self::Comfyui => "连接 ComfyUI，在每个模型中配置工作流与参数",
            Self::Tela => "连接外部 Tela 媒体服务",
            Self::Plugin => "QuickJS 沙箱纯数据脚本，无系统权限",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Auth {
    None,
    Password,
    Environment,
    File,
}

pub(super) struct Form {
    pub domain: ProviderKind,
    pub profile: Profile,
    pub fields: Vec<TextEdit>,
    pub password: SecretInput,
    pub auth: Auth,
    pub default_for: bool,
    pub changed_default: bool,
    pub existing: bool,
    pub deleting: bool,
    pub status: String,
    pub status_hint: Option<String>,
    pub cred_status: CredentialStatus,
    pub catalog_models: Vec<CatalogModel>,
    pub catalog_message: String,
    pub driver_menu: bool,
    pub overflow_menu: bool,
    pub show_advanced: bool,
    pub settings_state: SettingsFeatureState,
    pub connect_state: ConnectState,
    pub staged_plugin_profile: Option<Profile>,
    pub api_key_cleared: bool,
    pub renaming: bool,
    pub rename_edit: TextEdit,
    pub rename_was_focused: bool,
    pub saved_fingerprint: u64,
    pub field_errors: BTreeMap<Field, String>,
    pub last_focused_field: Option<Field>,
    pub password_was_focused: bool,
    pub catalog_modal: Option<CatalogModalState>,
    pub model_modal: Option<ModelModalState>,
    pub show_shared_graph: bool,
    pub confirm_remove_model: Option<String>,
}

fn text(value: impl Into<String>) -> TextEdit {
    TextEdit::new(value.into())
}

impl Form {
    pub fn blank_for(domain: ProviderKind) -> Self {
        let mut profile = Profile::new(
            Driver::Openai,
            format!("svc-{}", paida_core::project::uid()),
        );
        profile.kind = Some(domain);
        match domain {
            ProviderKind::Text => {
                profile.capabilities = vec![Capability::Chat];
                profile.set_chat_protocol(ChatProtocol::ChatCompletions);
            }
            ProviderKind::Media => {
                profile.capabilities = vec![Capability::Image];
                profile.chat_protocol = None;
            }
        }
        Self::from_with_kind(profile, domain, false, false)
    }

    pub fn from_preset(preset_id: &str) -> Self {
        let id = format!("svc-{}", paida_core::project::uid());
        let mut profile =
            apply_preset(preset_id, id.clone()).unwrap_or_else(|| Profile::new(Driver::Openai, id));
        profile.kind = Some(ProviderKind::Media);
        profile.chat_protocol = None;
        Self::from_with_kind(profile, ProviderKind::Media, false, false)
    }

    pub fn from_chat_preset(preset_id: &str) -> Self {
        let id = format!("svc-{}", paida_core::project::uid());
        let mut profile = Profile::new(Driver::Openai, id);
        profile.kind = Some(ProviderKind::Text);
        let mut protocol = ChatProtocol::ChatCompletions;
        if let Some(spec) = CHAT_PRESETS.iter().find(|p| p.id == preset_id) {
            profile.name = spec.name.to_owned();
            profile.preset_id = Some(spec.id.to_owned());
            profile.base_url = spec.base_url.to_owned();
            profile.auth_header = spec.auth_header.to_owned();
            profile.capabilities = vec![Capability::Chat];
            protocol = spec.protocol;
        }
        profile.set_chat_protocol(protocol);
        let mut form = Self::from_with_kind(profile, ProviderKind::Text, false, false);
        form.settings_state.discovery_protocol = Some(protocol);
        form.auth = Auth::Password;
        form
    }

    pub fn from_imported_plugin(mut imported: Profile, preview: PluginPreview) -> Self {
        imported.kind = Some(ProviderKind::Media);
        imported.chat_protocol = None;
        let mut shell = Profile::new(Driver::Plugin, imported.id.clone());
        shell.kind = Some(ProviderKind::Media);
        shell.auth_header = imported.auth_header.clone();
        shell.capabilities = imported
            .capabilities
            .iter()
            .copied()
            .filter(|c| *c != Capability::Chat)
            .collect();
        if shell.capabilities.is_empty() {
            shell.capabilities = vec![Capability::Image];
        }
        let mut form = Self::from_with_kind(shell, ProviderKind::Media, false, false);
        form.auth = Auth::Password;
        form.staged_plugin_profile = Some(imported);
        form.settings_state.staged_plugin = Some(preview);
        form
    }

    #[cfg(test)]
    pub fn from(profile: Profile, existing: bool, default_for: bool) -> Self {
        let domain = profile.effective_kind();
        Self::from_with_kind(profile, domain, existing, default_for)
    }

    pub fn from_with_kind(
        mut profile: Profile,
        domain: ProviderKind,
        existing: bool,
        default_for: bool,
    ) -> Self {
        use Field::*;
        let cred_status = profile
            .credential
            .as_ref()
            .map_or(CredentialStatus::None, Credential::status);
        profile.kind = Some(domain);
        let default_proto = match domain {
            ProviderKind::Text => {
                profile.driver = Driver::Openai;
                profile.capabilities = vec![Capability::Chat];
                profile.models.retain(|m| m.modality == ModelModality::Text);
                profile.size = None;
                profile.seconds = None;
                profile.max_references = None;
                profile.download_origins.clear();
                profile.options.clear();
                profile.http = None;
                profile.workflow = None;
                profile.workflows.clear();
                profile.plugin = None;
                let proto = profile
                    .chat_protocol
                    .or_else(|| {
                        profile
                            .models
                            .iter()
                            .find_map(|m| m.text_model.as_ref().map(|t| t.protocol))
                    })
                    .or_else(|| {
                        profile
                            .preset_id
                            .as_deref()
                            .and_then(|pid| CHAT_PRESETS.iter().find(|p| p.id == pid))
                            .map(|p| p.protocol)
                    })
                    .or_else(|| {
                        profile
                            .auth_header
                            .eq_ignore_ascii_case("x-api-key")
                            .then_some(ChatProtocol::AnthropicMessages)
                    })
                    .unwrap_or(ChatProtocol::ChatCompletions);
                profile.set_chat_protocol(proto);
                Some(proto)
            }
            ProviderKind::Media => {
                profile.chat_protocol = None;
                profile.models.retain(|m| m.modality != ModelModality::Text);
                profile.capabilities.retain(|c| *c != Capability::Chat);
                if !profile.models.is_empty() {
                    profile.sync_capabilities_from_models();
                } else if profile.capabilities.is_empty() {
                    profile.capabilities = vec![Capability::Image];
                }
                None
            }
        };
        let settings_state = SettingsFeatureState {
            discovery_protocol: default_proto,
            auth_header_choice: AuthHeaderChoice::from_header(&profile.auth_header),
            ..Default::default()
        };
        let mut f = Self {
            domain,
            fields: (0..Size as usize).map(|_| text("")).collect(),
            password: SecretInput::empty().single_line(),
            auth: Auth::None,
            existing,
            default_for,
            changed_default: false,
            deleting: false,
            status: String::new(),
            status_hint: None,
            cred_status,
            catalog_models: Vec::new(),
            catalog_message: String::new(),
            driver_menu: false,
            overflow_menu: false,
            show_advanced: false,
            settings_state,
            connect_state: ConnectState::default(),
            staged_plugin_profile: None,
            api_key_cleared: false,
            renaming: false,
            rename_edit: text(profile.name.clone()),
            rename_was_focused: false,
            saved_fingerprint: 0,
            field_errors: BTreeMap::new(),
            last_focused_field: None,
            password_was_focused: false,
            catalog_modal: None,
            model_modal: None,
            show_shared_graph: false,
            confirm_remove_model: None,
            profile,
        };
        let p = &f.profile;
        let (mode, reference) = match &p.credential {
            Some(Credential::Keychain(_)) => (Auth::Password, String::new()),
            Some(Credential::File(path)) => (Auth::File, path.to_string_lossy().to_string()),
            Some(Credential::Env(name)) => (Auth::Environment, name.clone()),
            None if !existing
                && matches!(p.driver, Driver::Openai | Driver::Custom | Driver::Plugin) =>
            {
                (Auth::Password, String::new())
            }
            None => (Auth::None, String::new()),
        };
        f.auth = mode;
        f.fields[Key as usize] = text(reference);
        f.fields[Name as usize] = text(p.name.clone());
        f.fields[Model as usize] = text(p.model.clone());
        f.fields[Address as usize] = text(p.base_url.clone());
        f.fields[AuthHeader as usize] = text(p.auth_header.clone());
        f.fields[Origins as usize] = text(p.download_origins.join(", "));
        if !p.options.is_empty() {
            f.fields[Extra as usize] = text(serde_json::to_string(&p.options).unwrap());
        }
        if let Some(size) = p.size {
            f.fields[Width as usize] = text(size.width.to_string());
            f.fields[Height as usize] = text(size.height.to_string());
        }
        if let Some(n) = p.seconds {
            f.fields[Seconds as usize] = text(n.to_string());
        }
        if let Some(n) = p.max_references {
            f.fields[Limit as usize] = text(n.to_string());
        }
        f.load_mapping();
        f.saved_fingerprint = f.current_fingerprint();
        f
    }

    pub fn value(&self, k: Field) -> &str {
        self.fields[k as usize].text.trim()
    }

    pub fn api_format(&self) -> ApiFormat {
        ApiFormat::from_profile_in(&self.profile, self.domain)
    }

    pub fn active_protocol(&self) -> Option<ChatProtocol> {
        match self.domain {
            ProviderKind::Text => Some(self.profile.effective_chat_protocol()),
            ProviderKind::Media => None,
        }
    }

    pub fn shows_media_fallback(&self) -> bool {
        self.domain == ProviderKind::Media
            && self.profile.models.is_empty()
            && matches!(
                self.profile.driver,
                Driver::Custom | Driver::Comfyui | Driver::Tela
            )
    }

    pub fn set_auth_header(&mut self, header: impl Into<String>) {
        let raw = header.into();
        self.settings_state.auth_header_choice = AuthHeaderChoice::from_header(&raw);
        self.profile.auth_header = raw.trim().to_owned();
        self.fields[Field::AuthHeader as usize] = text(raw);
    }

    pub fn switch_format(&mut self, fmt: ApiFormat) {
        if self.api_format() == fmt || !ApiFormat::options_for(self.domain).contains(&fmt) {
            return;
        }
        let driver = fmt.driver();
        if driver != Driver::Comfyui && !self.profile.workflows.is_empty() {
            self.status = "此连接已配置模型工作流。请添加另一条连接使用其他协议。".into();
            return;
        }
        if driver != Driver::Tela && self.profile.models.iter().any(|m| m.tela.is_some()) {
            self.status = "此连接已配置 H3 转换。请添加另一条连接，或先将这些模型切回通用。".into();
            return;
        }
        self.profile.driver = driver;
        if let Some(proto) = fmt.chat_protocol() {
            self.profile.set_chat_protocol(proto);
            self.settings_state.discovery_protocol = Some(proto);
            let cur = self.value(Field::AuthHeader);
            if proto == ChatProtocol::AnthropicMessages {
                if cur.is_empty() || cur.eq_ignore_ascii_case("authorization") {
                    self.set_auth_header("x-api-key");
                }
            } else if cur.eq_ignore_ascii_case("x-api-key") {
                self.set_auth_header("Authorization");
            }
        } else {
            self.profile.chat_protocol = None;
            self.settings_state.discovery_protocol = None;
            if self
                .value(Field::AuthHeader)
                .eq_ignore_ascii_case("x-api-key")
            {
                self.set_auth_header("Authorization");
            }
            if driver == Driver::Custom && self.profile.http.is_none() {
                self.profile.http = Some(HttpMapping::simple("/generate"));
                self.load_mapping();
            }
            if driver == Driver::Comfyui {
                self.show_shared_graph = false;
                self.load_mapping();
            }
        }
        self.field_errors.clear();
    }

    pub fn load_mapping(&mut self) {
        use Field::*;
        if let Some(http) = &self.profile.http {
            self.fields[Url as usize] = text(http.submit_path.clone());
            self.fields[Body as usize] = text(http.body.to_string());
            self.fields[Result as usize] = text(http.result_url.clone().unwrap_or_default());
            self.fields[Base64 as usize] = text(http.result_base64.clone().unwrap_or_default());
            self.fields[Poll as usize] = text(http.poll_path.clone().unwrap_or_default());
        }
        if let Some(flow) = &self.profile.workflow {
            self.fields[Output as usize] = text(flow.output_node.clone().unwrap_or_default());
            for (k, name) in [
                (Prompt, "prompt"),
                (Image, "image"),
                (Mask, "mask"),
                (Seed, "seed"),
            ] {
                self.fields[k as usize] = text(
                    flow.bindings
                        .get(name)
                        .map(|v| v.join(","))
                        .unwrap_or_default(),
                );
            }
        }
    }

    fn opt(&self, k: Field) -> Option<String> {
        let value = self.value(k);
        (!value.is_empty()).then(|| value.to_owned())
    }

    pub fn draft_profile(&self) -> Profile {
        let mut p = self.profile.clone();
        p.kind = Some(self.domain);
        let raw_name = self.value(Field::Name);
        p.base_url = self.value(Field::Address).trim_end_matches('/').to_owned();
        p.name = if !raw_name.is_empty() {
            raw_name.to_owned()
        } else if !self.existing && !p.base_url.is_empty() {
            derive_blank_name(&p.base_url, self.domain)
        } else {
            String::new()
        };
        p.model = self.value(Field::Model).to_owned();
        p.auth_header =
            normalize_auth_header(self.value(Field::AuthHeader), self.active_protocol());
        p.credential = if self.api_key_cleared {
            None
        } else {
            match self.auth {
                Auth::None => None,
                Auth::Environment => Some(Credential::Env(self.value(Field::Key).to_string())),
                Auth::File => Some(Credential::File(self.value(Field::Key).into())),
                Auth::Password => p
                    .credential
                    .filter(|v| matches!(v, Credential::Keychain(_))),
            }
        };
        match self.domain {
            ProviderKind::Text => {
                p.driver = Driver::Openai;
                p.capabilities = vec![Capability::Chat];
                p.models.retain(|m| m.modality == ModelModality::Text);
                let proto = p.effective_chat_protocol();
                p.set_chat_protocol(proto);
                p.size = None;
                p.seconds = None;
                p.max_references = None;
                p.download_origins.clear();
                p.options.clear();
                p.http = None;
                p.workflow = None;
                p.workflows.clear();
                p.plugin = None;
            }
            ProviderKind::Media => {
                p.chat_protocol = None;
                p.models.retain(|m| m.modality != ModelModality::Text);
                p.capabilities.retain(|c| *c != Capability::Chat);
                if !p.models.is_empty() {
                    p.sync_capabilities_from_models();
                } else if p.capabilities.is_empty() {
                    p.capabilities = vec![Capability::Image];
                }
            }
        }
        p
    }

    /// Read the model-less fields before the model list hides them.
    /// Check all four first, so an incomplete edit cannot partially apply.
    pub fn capture_media_defaults(&mut self) -> Result<(), String> {
        let (size, seconds, limit) = self.media_defaults()?;
        self.profile.size = size;
        self.profile.seconds = seconds;
        self.profile.max_references = limit;
        Ok(())
    }

    pub(super) fn media_defaults(
        &self,
    ) -> Result<(Option<Dimensions>, Option<u32>, Option<usize>), String> {
        use Field::*;
        if !self.shows_media_fallback() {
            return Ok((
                self.profile.size,
                self.profile.seconds,
                self.profile.max_references,
            ));
        }
        if self.value(Width).is_empty() != self.value(Height).is_empty() {
            return Err("请同时指定宽和高".into());
        }
        let size = if self.value(Width).is_empty() {
            None
        } else {
            Some(
                Dimensions {
                    width: self.value(Width).parse().map_err(|_| "请检查宽度")?,
                    height: self.value(Height).parse().map_err(|_| "请检查高度")?,
                }
                .checked()?,
            )
        };
        let seconds = self
            .opt(Seconds)
            .map(|s| s.parse().map_err(|_| "请检查时长"))
            .transpose()?;
        let limit = self
            .opt(Limit)
            .map(|s| s.parse().map_err(|_| "请检查参考图上限"))
            .transpose()?;
        if seconds.is_some_and(|s| !(1..=600).contains(&s)) {
            return Err("请填写 1 至 600 秒的时长".into());
        }
        if limit.is_some_and(|n| !(1..=16).contains(&n)) {
            return Err("请填写 1 至 16 的参考图上限".into());
        }
        Ok((size, seconds, limit))
    }

    pub fn build(&mut self) -> std::result::Result<Profile, String> {
        use Field::*;
        if self.domain == ProviderKind::Media
            && self.profile.driver == Driver::Plugin
            && self.staged_plugin_profile.is_some()
            && self.profile.plugin.is_none()
        {
            return Err("请先在插件预览中核对权限与摘要，并点击「确认导入」后再保存".into());
        }
        let raw_hdr = self.value(AuthHeader);
        if !raw_hdr.is_empty() {
            validate_auth_header(raw_hdr)?;
        }
        self.capture_media_defaults()?;
        let mut p = self.draft_profile();
        if !self.existing && self.value(Name).is_empty() && !p.name.is_empty() {
            self.profile.name = p.name.clone();
            self.fields[Name as usize] = text(p.name.clone());
        }
        if self.domain == ProviderKind::Text {
            paida_generation::validate_profile(&p)?;
            return Ok(p);
        }
        p.download_origins = self
            .value(Origins)
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        p.options =
            if !matches!(p.driver, Driver::Openai | Driver::Tela) || self.value(Extra).is_empty() {
                Default::default()
            } else {
                serde_json::from_str(self.value(Extra)).map_err(|_| "扩展参数需为 JSON 对象")?
            };
        if p.driver == Driver::Custom {
            let mut mapping = p
                .http
                .take()
                .unwrap_or_else(|| HttpMapping::simple("/generate"));
            mapping.submit_path = self.value(Url).into();
            mapping.body = serde_json::from_str(self.value(Body))
                .map_err(|_| "请求体模板不是有效的 JSON 对象")?;
            mapping.result_url = self.opt(Result);
            mapping.result_base64 = self.opt(Base64);
            mapping.poll_path = self.opt(Poll);
            p.http = Some(mapping);
        } else {
            p.http = None;
        }
        if p.driver != Driver::Comfyui {
            p.workflow = None;
        }
        if p.driver != Driver::Plugin {
            p.plugin = None;
        }
        if let Some(flow) = p.workflow.as_mut() {
            self.edit_shared_bindings(flow);
        }
        paida_generation::validate_profile(&p)?;
        Ok(p)
    }

    pub fn edit_shared_bindings(&self, flow: &mut Workflow) {
        use Field::*;
        flow.output_node = self.opt(Output);
        for (k, key) in [
            (Prompt, "prompt"),
            (Image, "image"),
            (Mask, "mask"),
            (Seed, "seed"),
        ] {
            let fields = self
                .value(k)
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>();
            if fields.is_empty() {
                flow.bindings.remove(key);
            } else {
                flow.bindings.insert(key.to_owned(), fields);
            }
        }
    }

    pub fn import(&mut self, path: &Path) -> std::result::Result<(), String> {
        let json = read_json_mapping(path)?;
        match self.profile.driver {
            Driver::Comfyui => self.profile.workflow = Some(Workflow::import(json)?),
            Driver::Custom => {
                self.profile.http = Some(
                    serde_json::from_value(json).map_err(|_| "HTTP 映射格式无效，请检查字段")?,
                )
            }
            _ => return Err("当前服务不支持导入映射".into()),
        }
        self.load_mapping();
        Ok(())
    }

    pub fn stage_plugin_update(&mut self, imported: Profile, preview: PluginPreview) {
        self.profile.driver = Driver::Plugin;
        self.staged_plugin_profile = Some(imported);
        self.settings_state.staged_plugin = Some(preview);
        self.status = "已解析插件预览，核对名称与 SHA-256 摘要后点击「应用更新」并保存".into();
    }

    /// Applies staged plugin update while keeping `profile.id`, `base_url`,
    /// `auth_header`, `credential`, and manual model overrides intact.
    pub fn apply_staged_plugin_update(&mut self) -> bool {
        let Some(staged) = self.staged_plugin_profile.take() else {
            return false;
        };
        self.profile.driver = Driver::Plugin;
        self.profile.plugin = staged.plugin;
        if self.value(Field::Name).is_empty() && !staged.name.trim().is_empty() {
            self.profile.name = staged.name.clone();
            self.fields[Field::Name as usize] = text(staged.name);
        }
        if !staged.models.is_empty() {
            let mut merged = self.profile.models.clone();
            for incoming in staged.models {
                if let Some(existing) = merged.iter_mut().find(|m| m.id == incoming.id) {
                    if existing.source != ModelSource::Manual {
                        *existing = incoming;
                    } else {
                        existing.unlisted = false;
                    }
                } else {
                    merged.push(incoming);
                }
            }
            self.profile.models = merged;
            self.profile.sync_capabilities_from_models();
            if self.profile.model.trim().is_empty()
                && let Some(first) = self.profile.models.iter().find(|m| m.enabled)
            {
                self.profile.model = first.id.clone();
                self.fields[Field::Model as usize] = text(first.id.clone());
            }
        }
        self.settings_state.staged_plugin = None;
        self.status = if self.value(Field::Address).is_empty() {
            "已载入插件，请填写 Base URL 与身份凭据（将自动保存）".into()
        } else {
            "已应用插件更新（保留原服务 ID 与凭据引用）".into()
        };
        true
    }

    pub fn set_discovery_results(
        &mut self,
        source: DiscoverySource,
        rows: Vec<DirectoryEntry>,
        _candidates: Vec<ModelEntry>,
        message: String,
        hint: Option<String>,
    ) {
        self.connect_state
            .directory
            .replace(source, rows, message.clone(), hint.clone());
        self.catalog_message = message;
        self.status_hint = hint;
    }

    pub fn reconcile_unlisted(&mut self) {
        if self.catalog_models.is_empty() {
            return;
        }
        for m in &mut self.profile.models {
            m.unlisted = !self.catalog_models.iter().any(|c| c.id == m.id);
        }
    }

    pub fn remove_model(&mut self, idx: usize) {
        if idx >= self.profile.models.len() {
            return;
        }
        let removed_id = self.profile.models.remove(idx).id;
        self.confirm_remove_model = None;
        self.profile
            .workflows
            .retain(|wf| wf.model_id != removed_id);
        if self.profile.model.trim() == removed_id {
            self.profile.model.clear();
            self.fields[Field::Model as usize] = text("");
        }
        self.profile.sync_capabilities_from_models();
        if self.profile.models.is_empty()
            && self.profile.driver == Driver::Comfyui
            && self.profile.workflow.is_none()
        {
            self.profile.capabilities.clear();
        }
    }

    pub fn close_transient(&mut self) -> bool {
        if self.confirm_remove_model.take().is_some() {
            return true;
        }
        if self.catalog_modal.take().is_some() {
            return true;
        }
        if let Some(m) = self.model_modal.as_mut() {
            if m.language.help.take().is_some() {
                return true;
            }
            if m.language.level_slot.is_some() {
                m.language.stop_level_edit();
                m.error = None;
                return true;
            }
        }
        if self.model_modal.take().is_some() {
            return true;
        }
        if self.renaming {
            self.cancel_rename();
            return true;
        }
        if self.driver_menu || self.overflow_menu {
            self.driver_menu = false;
            self.overflow_menu = false;
            self.deleting = false;
            return true;
        }
        if self.settings_state.close_transient() {
            return true;
        }
        if self.show_advanced {
            self.show_advanced = false;
            return true;
        }
        false
    }
}

pub(super) fn read_json_mapping(path: &Path) -> Result<Value, String> {
    use std::io::Read;
    const LIMIT: u64 = 6 * 1024 * 1024;
    if !path
        .metadata()
        .is_ok_and(|v| v.is_file() && v.len() <= LIMIT)
    {
        return Err("请使用 6 MiB 以内的 JSON 文件".into());
    }
    let file = std::fs::File::open(path).map_err(|_| "文件不可读")?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "文件不可读")?;
    if bytes.len() as u64 > LIMIT {
        return Err("请使用 6 MiB 以内的 JSON 文件".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "JSON 格式错误".into())
}
