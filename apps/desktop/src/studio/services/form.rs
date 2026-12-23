//! Form state and conservative model/plugin draft helpers for provider Settings.
use paida_feature_connect::{ConnectState, DirectoryEntry, DiscoverySource};
use paida_feature_settings::{
    AUTH_HEADER_PRESETS, AuthHeaderChoice, CHAT_PRESETS, PluginPreview, SettingsFeatureState,
    VideoProfileDraft, format_csv_strings, format_csv_u32, normalize_auth_header,
    parse_csv_durations, parse_csv_strings, parse_csv_voices, parse_opt_u32, parse_opt_u64,
    parse_opt_usize, validate_auth_header,
};
use paida_generation::{
    AudioControl, Capability, CatalogModel, Credential, CredentialStatus, Dimensions, Driver,
    HttpMapping, ModelEntry, ModelModality, ModelSource, Profile, TextModel, VideoProfile,
    Workflow, apply_preset, chat::ChatProtocol,
};
use rune::{SecretInput, TextEdit};
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Copy)]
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
    NewModel,
    NewModelLabel,
    ModelLabel,
    ModelContextWindow,
    ModelMaxOutput,
    ModelVoices,
    ModelDurations,
    ModelAspectRatios,
    ModelResolutions,
    ModelMaxImages,
    ModelMaxVideos,
    VideoProfSeconds,
    VideoProfResolution,
    VideoProfRatios,
    Size,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Auth {
    None,
    Password,
    Environment,
    File,
}

pub(super) struct Form {
    pub profile: Profile,
    pub fields: Vec<TextEdit>,
    pub password: SecretInput,
    pub auth: Auth,
    pub tab: usize,
    pub default_for: bool,
    pub changed_default: bool,
    pub existing: bool,
    pub deleting: bool,
    pub status: String,
    pub status_hint: Option<String>,
    pub cred_status: CredentialStatus,
    pub selected_model: usize,
    pub catalog_models: Vec<CatalogModel>,
    pub catalog_message: String,
    pub driver_menu: bool,
    pub overflow_menu: bool,
    pub adding_model: bool,
    pub new_model_modality: ModelModality,
    pub editing_model: Option<usize>,
    pub editing_meta: bool,
    pub show_advanced: bool,
    pub discovery_query: TextEdit,
    pub discovery_candidates: Vec<ModelEntry>,
    pub settings_state: SettingsFeatureState,
    pub connect_state: ConnectState,
    pub staged_plugin_profile: Option<Profile>,
}

fn text(value: impl Into<String>) -> TextEdit {
    TextEdit::new(value.into())
}

impl Form {
    pub fn blank() -> Self {
        Self::from(
            Profile::new(
                Driver::Openai,
                format!("svc-{}", paida_core::project::uid()),
            ),
            false,
            false,
        )
    }

    pub fn from_preset(preset_id: &str) -> Self {
        let id = format!("svc-{}", paida_core::project::uid());
        let profile =
            apply_preset(preset_id, id.clone()).unwrap_or_else(|| Profile::new(Driver::Openai, id));
        Self::from(profile, false, false)
    }

    pub fn from_chat_preset(preset_id: &str) -> Self {
        let id = format!("svc-{}", paida_core::project::uid());
        let mut profile = Profile::new(Driver::Openai, id);
        let mut protocol = ChatProtocol::ChatCompletions;
        if let Some(spec) = CHAT_PRESETS.iter().find(|p| p.id == preset_id) {
            profile.name = spec.name.to_owned();
            profile.preset_id = Some(spec.id.to_owned());
            profile.base_url = spec.base_url.to_owned();
            profile.auth_header = spec.auth_header.to_owned();
            profile.capabilities = vec![Capability::Chat];
            protocol = spec.protocol;
        }
        let mut form = Self::from(profile, false, false);
        form.settings_state.discovery_protocol = Some(protocol);
        form.auth = Auth::Password;
        form
    }

    pub fn from_imported_plugin(imported: Profile, preview: PluginPreview) -> Self {
        let mut form = Self::from(imported, false, false);
        form.auth = Auth::Password;
        form.editing_meta = true;
        form.settings_state.staged_plugin = Some(preview);
        form
    }

    pub fn from(profile: Profile, existing: bool, default_for: bool) -> Self {
        use Field::*;
        let cred_status = profile
            .credential
            .as_ref()
            .map_or(CredentialStatus::None, Credential::status);
        let default_mod = default_modality_for_profile(&profile);
        let default_proto = profile
            .models
            .iter()
            .find_map(|m| m.text_model.as_ref().map(|t| t.protocol))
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
            });
        let settings_state = SettingsFeatureState {
            discovery_protocol: default_proto,
            auth_header_choice: AuthHeaderChoice::from_header(&profile.auth_header),
            ..Default::default()
        };
        let mut f = Self {
            fields: (0..Size as usize).map(|_| text("")).collect(),
            password: SecretInput::empty().single_line(),
            auth: Auth::None,
            tab: 0,
            existing,
            default_for,
            changed_default: false,
            deleting: false,
            status: String::new(),
            status_hint: None,
            cred_status,
            selected_model: 0,
            catalog_models: Vec::new(),
            catalog_message: String::new(),
            driver_menu: false,
            overflow_menu: false,
            adding_model: false,
            new_model_modality: default_mod,
            editing_model: None,
            editing_meta: !existing,
            show_advanced: false,
            discovery_query: text(""),
            discovery_candidates: Vec::new(),
            settings_state,
            connect_state: ConnectState::default(),
            staged_plugin_profile: None,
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
        f
    }

    pub fn value(&self, k: Field) -> &str {
        self.fields[k as usize].text.trim()
    }

    pub fn active_protocol(&self) -> Option<ChatProtocol> {
        self.settings_state.discovery_protocol.or_else(|| {
            self.profile
                .models
                .iter()
                .find_map(|m| m.text_model.as_ref().map(|t| t.protocol))
        })
    }

    pub fn set_auth_header(&mut self, header: impl Into<String>) {
        let raw = header.into();
        self.settings_state.auth_header_choice = AuthHeaderChoice::from_header(&raw);
        self.profile.auth_header = raw.trim().to_owned();
        self.fields[Field::AuthHeader as usize] = text(raw);
    }

    pub fn is_custom_auth_header(&self) -> bool {
        let cur = self.value(Field::AuthHeader);
        !cur.is_empty()
            && !AUTH_HEADER_PRESETS
                .iter()
                .any(|(_, hdr, _)| cur.eq_ignore_ascii_case(hdr))
    }

    pub fn switch(&mut self, driver: Driver) {
        if self.profile.driver == driver {
            return;
        }
        let old = self.profile.clone();
        let mut new = Profile::new(driver, old.id);
        new.name = self.value(Field::Name).into();
        new.base_url = self.value(Field::Address).to_owned();
        new.auth_header = normalize_auth_header(self.value(Field::AuthHeader), None);
        new.capabilities = old.capabilities;
        if driver == Driver::Custom {
            new.http = Some(HttpMapping::simple("/generate"));
        }
        if driver == Driver::Plugin {
            new.plugin = old.plugin;
            new.models = old.models;
        }
        let existing = self.existing;
        let tab = self.tab;
        let changed_default = self.changed_default;
        let editing_meta = self.editing_meta;
        let prev_auth = self.auth;
        *self = Self::from(new, existing, self.default_for);
        self.changed_default = changed_default;
        self.tab = tab;
        self.editing_meta = editing_meta;
        if existing {
            self.auth = prev_auth;
        }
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
        p.name = self.value(Field::Name).to_owned();
        p.model = self.value(Field::Model).to_owned();
        p.base_url = self.value(Field::Address).trim_end_matches('/').to_owned();
        p.auth_header =
            normalize_auth_header(self.value(Field::AuthHeader), self.active_protocol());
        p.credential = match self.auth {
            Auth::None => None,
            Auth::Environment => Some(Credential::Env(self.value(Field::Key).to_string())),
            Auth::File => Some(Credential::File(self.value(Field::Key).into())),
            Auth::Password => p
                .credential
                .filter(|v| matches!(v, Credential::Keychain(_))),
        };
        if !p.models.is_empty() {
            p.sync_capabilities_from_models();
        }
        p
    }

    pub fn build(&mut self) -> std::result::Result<Profile, String> {
        use Field::*;
        if let Some(idx) = self.editing_model {
            self.commit_model_draft(idx)?;
        }
        let raw_hdr = self.value(AuthHeader);
        if !raw_hdr.is_empty() {
            validate_auth_header(raw_hdr)?;
        }
        let mut p = self.draft_profile();
        if (self.value(Width).is_empty()) != (self.value(Height).is_empty()) {
            return Err("请同时指定宽和高".into());
        }
        p.size = if self.value(Width).is_empty() {
            None
        } else {
            Some(Dimensions {
                width: self.value(Width).parse().map_err(|_| "请检查宽度")?,
                height: self.value(Height).parse().map_err(|_| "请检查高度")?,
            })
        };
        p.seconds = self
            .opt(Seconds)
            .map(|s| s.parse().map_err(|_| "请检查时长"))
            .transpose()?;
        p.max_references = self
            .opt(Limit)
            .map(|s| s.parse().map_err(|_| "请检查参考图上限"))
            .transpose()?;
        p.download_origins = self
            .value(Origins)
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        p.options = if self.value(Extra).is_empty() {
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
        }
        if let Some(flow) = p.workflow.as_mut() {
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
        paida_generation::validate_profile(&p)?;
        Ok(p)
    }

    pub fn import(&mut self, path: &Path) -> std::result::Result<(), String> {
        if !path
            .metadata()
            .is_ok_and(|v| v.is_file() && v.len() <= 6 * 1024 * 1024)
        {
            return Err("请使用 6 MiB 以内的 JSON 文件".into());
        }
        let json: Value = serde_json::from_slice(&std::fs::read(path).map_err(|_| "文件不可读")?)
            .map_err(|_| "JSON 格式错误")?;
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
                && let Some(first) = self.profile.models.first()
            {
                self.profile.model = first.id.clone();
                self.fields[Field::Model as usize] = text(first.id.clone());
            }
        }
        self.settings_state.staged_plugin = None;
        self.status = if self.value(Field::Address).is_empty() {
            "已载入插件。请填写 Base URL 与鉴权信息后点击「保存」".into()
        } else {
            "已应用插件更新（保留原服务 ID 与凭据引用），请点击「保存」生效".into()
        };
        true
    }

    pub fn add_model(&mut self, id: String, source: ModelSource) {
        self.add_model_with(id, String::new(), self.new_model_modality, source);
    }

    pub fn add_model_with(
        &mut self,
        id: String,
        label: String,
        modality: ModelModality,
        source: ModelSource,
    ) {
        let id = id.trim().to_owned();
        if id.is_empty() || self.profile.models.iter().any(|m| m.id == id) {
            return;
        }
        let mut entry = ModelEntry::new(id.clone(), modality);
        entry.label = if label.trim().is_empty() {
            id.clone()
        } else {
            label.trim().chars().take(80).collect()
        };
        entry.source = source;
        if modality == ModelModality::Text {
            entry.text_model = Some(TextModel {
                protocol: self
                    .settings_state
                    .discovery_protocol
                    .unwrap_or(ChatProtocol::ChatCompletions),
                ..Default::default()
            });
        }
        entry.unlisted =
            !self.catalog_models.is_empty() && !self.catalog_models.iter().any(|c| c.id == id);
        self.profile.models.push(entry);
        self.profile.sync_capabilities_from_models();
        if self.profile.model.trim().is_empty() {
            self.profile.model = id.clone();
            self.fields[Field::Model as usize] = text(id);
        }
        self.selected_model = self.profile.models.len().saturating_sub(1);
    }

    pub fn open_model_drawer(&mut self, idx: usize) {
        if self.editing_model == Some(idx) {
            let _ = self.commit_model_draft(idx);
            self.editing_model = None;
            return;
        }
        if let Some(prev) = self.editing_model {
            let _ = self.commit_model_draft(prev);
        }
        if self.profile.models.get(idx).is_some() {
            self.editing_model = Some(idx);
            self.load_model_draft(idx);
        }
    }

    pub fn load_model_draft(&mut self, idx: usize) {
        use Field::*;
        let Some(m) = self.profile.models.get(idx) else {
            return;
        };
        self.fields[ModelLabel as usize] = text(m.label.clone());
        let tm = m.text_model.as_ref();
        self.fields[ModelContextWindow as usize] = text(
            tm.and_then(|t| t.context_window)
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        self.fields[ModelMaxOutput as usize] = text(
            tm.and_then(|t| t.max_output_tokens)
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        self.fields[ModelVoices as usize] = text(format_csv_strings(&m.voices));
        self.fields[ModelDurations as usize] = text(format_csv_u32(&m.durations));
        self.fields[ModelAspectRatios as usize] = text(format_csv_strings(&m.aspect_ratios));
        self.fields[ModelResolutions as usize] = text(format_csv_strings(&m.resolutions));
        self.fields[ModelMaxImages as usize] = text(
            m.max_input_images
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        self.fields[ModelMaxVideos as usize] = text(
            m.max_input_videos
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        self.fields[VideoProfSeconds as usize] = text("");
        self.fields[VideoProfResolution as usize] = text("");
        self.fields[VideoProfRatios as usize] = text("");
    }

    pub fn commit_model_draft(&mut self, idx: usize) -> std::result::Result<(), String> {
        use Field::*;
        let Some(m) = self.profile.models.get_mut(idx) else {
            return Ok(());
        };
        let label = self.fields[ModelLabel as usize].text.trim();
        if label.chars().count() > 80 {
            return Err("模型显示名称不能超过 80 个字符".into());
        }
        m.label = label.to_owned();
        match m.modality {
            ModelModality::Text => {
                let ctx =
                    parse_opt_u64(&self.fields[ModelContextWindow as usize].text, "上下文窗口")?;
                let max_out =
                    parse_opt_u32(&self.fields[ModelMaxOutput as usize].text, "最大输出 token")?;
                let tm = m.text_model.get_or_insert_with(TextModel::default);
                tm.context_window = ctx;
                tm.max_output_tokens = max_out;
                tm.validate()?;
            }
            ModelModality::Audio => {
                m.voices = parse_csv_voices(&self.fields[ModelVoices as usize].text)?;
                let allows_dur = m
                    .capabilities
                    .iter()
                    .any(|c| matches!(c, Capability::Music | Capability::SoundEffect));
                m.durations = if allows_dur {
                    parse_csv_durations(&self.fields[ModelDurations as usize].text)?
                } else {
                    vec![]
                };
            }
            ModelModality::Image => {
                m.aspect_ratios =
                    parse_csv_strings(&self.fields[ModelAspectRatios as usize].text, 32, 32)?;
                m.resolutions =
                    parse_csv_strings(&self.fields[ModelResolutions as usize].text, 64, 32)?;
                m.max_input_images =
                    parse_opt_usize(&self.fields[ModelMaxImages as usize].text, "参考图上限", 16)?;
            }
            ModelModality::Video => {
                m.aspect_ratios =
                    parse_csv_strings(&self.fields[ModelAspectRatios as usize].text, 32, 32)?;
                m.resolutions =
                    parse_csv_strings(&self.fields[ModelResolutions as usize].text, 64, 32)?;
                m.durations = parse_csv_durations(&self.fields[ModelDurations as usize].text)?;
                m.max_input_images =
                    parse_opt_usize(&self.fields[ModelMaxImages as usize].text, "参考图上限", 16)?;
                m.max_input_videos = parse_opt_usize(
                    &self.fields[ModelMaxVideos as usize].text,
                    "参考视频上限",
                    8,
                )?;
            }
        }
        m.validate()?;
        self.profile.sync_capabilities_from_models();
        Ok(())
    }

    pub fn set_model_modality(&mut self, idx: usize, modality: ModelModality) {
        let Some(m) = self.profile.models.get_mut(idx) else {
            return;
        };
        if m.modality == modality {
            return;
        }
        m.modality = modality;
        m.capabilities = match modality {
            ModelModality::Text => vec![Capability::Chat],
            ModelModality::Audio => vec![Capability::Speech],
            ModelModality::Image => vec![Capability::Image],
            ModelModality::Video => vec![Capability::Video],
        };
        match modality {
            ModelModality::Text => {
                m.text_model = Some(TextModel::default());
                m.audio_control = AudioControl::Unknown;
                m.aspect_ratios.clear();
                m.resolutions.clear();
                m.durations.clear();
                m.voices.clear();
                m.video_profiles.clear();
                m.image_profiles.clear();
                m.edit_profiles.clear();
                m.max_input_images = None;
                m.max_input_videos = None;
            }
            ModelModality::Audio => {
                m.text_model = None;
                m.audio_control = AudioControl::Unknown;
                m.aspect_ratios.clear();
                m.resolutions.clear();
                m.durations.clear();
                m.video_profiles.clear();
                m.image_profiles.clear();
                m.edit_profiles.clear();
                m.max_input_images = None;
                m.max_input_videos = None;
            }
            ModelModality::Image => {
                m.text_model = None;
                m.audio_control = AudioControl::Unknown;
                m.voices.clear();
                m.video_profiles.clear();
                m.durations.clear();
                m.max_input_videos = None;
            }
            ModelModality::Video => {
                m.text_model = None;
                m.voices.clear();
                m.image_profiles.clear();
                m.edit_profiles.clear();
            }
        }
        self.profile.sync_capabilities_from_models();
        self.load_model_draft(idx);
    }

    pub fn add_video_profile_row(&mut self, idx: usize) -> std::result::Result<(), String> {
        let draft = VideoProfileDraft {
            seconds: self.fields[Field::VideoProfSeconds as usize].text.clone(),
            resolution: self.fields[Field::VideoProfResolution as usize]
                .text
                .clone(),
            aspect_ratios: self.fields[Field::VideoProfRatios as usize].text.clone(),
        };
        let (seconds, resolution, aspect_ratios) = draft.parse()?;
        let vp = VideoProfile {
            seconds,
            resolution,
            aspect_ratios,
        };
        vp.validate()?;
        let Some(m) = self.profile.models.get_mut(idx) else {
            return Ok(());
        };
        if let Some(existing) = m
            .video_profiles
            .iter_mut()
            .find(|row| row.seconds == vp.seconds && row.resolution == vp.resolution)
        {
            existing.aspect_ratios = vp.aspect_ratios;
        } else {
            m.video_profiles.push(vp);
        }
        self.fields[Field::VideoProfSeconds as usize] = text("");
        self.fields[Field::VideoProfResolution as usize] = text("");
        self.fields[Field::VideoProfRatios as usize] = text("");
        Ok(())
    }

    pub fn set_discovery_results(
        &mut self,
        source: DiscoverySource,
        rows: Vec<DirectoryEntry>,
        candidates: Vec<ModelEntry>,
        message: String,
        hint: Option<String>,
    ) {
        self.discovery_candidates = candidates;
        self.connect_state
            .directory
            .replace(source, rows, message.clone(), hint.clone());
        self.catalog_message = message;
        self.status_hint = hint;
    }

    pub fn import_selected_discovered(&mut self) -> usize {
        let ids = self.connect_state.directory.selected_ids();
        let mut added = 0usize;
        for id in ids {
            let Some(candidate) = self
                .discovery_candidates
                .iter()
                .find(|m| m.id == id)
                .cloned()
            else {
                continue;
            };
            if let Some(existing) = self.profile.models.iter_mut().find(|m| m.id == id) {
                if existing.source != ModelSource::Manual {
                    *existing = candidate;
                    added += 1;
                }
            } else {
                self.profile.models.push(candidate);
                added += 1;
            }
        }
        if added > 0 {
            self.profile.sync_capabilities_from_models();
            if self.profile.model.trim().is_empty()
                && let Some(first) = self.profile.models.first()
            {
                self.profile.model = first.id.clone();
                self.fields[Field::Model as usize] = text(first.id.clone());
            }
            self.connect_state.directory.clear_selection();
        }
        added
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
        if self.profile.model == removed_id {
            let next = self
                .profile
                .models
                .first()
                .map(|m| m.id.clone())
                .unwrap_or_default();
            self.profile.model = next.clone();
            self.fields[Field::Model as usize] = text(next);
        }
        self.profile.sync_capabilities_from_models();
        self.selected_model = self.selected_model.saturating_sub(1);
        self.editing_model = match self.editing_model {
            Some(open) if open == idx => None,
            Some(open) if open > idx => Some(open - 1),
            other => other,
        };
    }

    pub fn toggle_default_model(&mut self, idx: usize, allow_clear: bool) {
        let Some(model) = self.profile.models.get(idx) else {
            return;
        };
        let next = if allow_clear && self.profile.model == model.id {
            String::new()
        } else {
            model.id.clone()
        };
        self.profile.model = next.clone();
        self.fields[Field::Model as usize] = text(next);
    }

    pub fn close_transient(&mut self) -> bool {
        if self.driver_menu || self.overflow_menu {
            self.driver_menu = false;
            self.overflow_menu = false;
            return true;
        }
        if self.adding_model {
            self.adding_model = false;
            return true;
        }
        if let Some(idx) = self.editing_model.take() {
            let _ = self.commit_model_draft(idx);
            return true;
        }
        if self.settings_state.close_transient() {
            return true;
        }
        if self.show_advanced {
            self.show_advanced = false;
            return true;
        }
        if self.editing_meta && self.existing {
            self.editing_meta = false;
            return true;
        }
        false
    }
}

fn default_modality_for_profile(profile: &Profile) -> ModelModality {
    if !profile.capabilities.is_empty()
        && profile.capabilities.iter().all(|c| *c == Capability::Chat)
    {
        ModelModality::Text
    } else if !profile.capabilities.is_empty() && profile.capabilities.iter().all(|c| c.audio()) {
        ModelModality::Audio
    } else if !profile.capabilities.is_empty() && profile.capabilities.iter().all(|c| c.video()) {
        ModelModality::Video
    } else {
        ModelModality::Image
    }
}
