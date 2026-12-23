use paida_generation::{
    CatalogModel, Credential, CredentialStatus, Dimensions, Driver, HttpMapping, ModelEntry,
    Profile, Workflow, apply_preset,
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
    pub editing_model: Option<usize>,
    pub editing_meta: bool,
    pub show_advanced: bool,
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
        let profile = apply_preset(preset_id, id.clone())
            .unwrap_or_else(|| Profile::new(Driver::Openai, id));
        Self::from(profile, false, false)
    }

    pub fn from(profile: Profile, existing: bool, default_for: bool) -> Self {
        use Field::*;
        let cred_status = profile
            .credential
            .as_ref()
            .map_or(CredentialStatus::None, Credential::status);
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
            editing_model: None,
            editing_meta: !existing,
            show_advanced: false,
            profile,
        };
        let p = &f.profile;
        let (mode, reference) = match &p.credential {
            Some(Credential::Keychain(_)) => (Auth::Password, String::new()),
            Some(Credential::File(path)) => (Auth::File, path.to_string_lossy().to_string()),
            Some(Credential::Env(name)) => (Auth::Environment, name.clone()),
            None if !existing && matches!(p.driver, Driver::Openai | Driver::Custom) => {
                (Auth::Password, String::new())
            }
            None => (Auth::None, String::new()),
        };
        f.auth = mode;
        f.fields[Key as usize] = text(reference);
        f.fields[Name as usize] = text(p.name.clone());
        f.fields[Model as usize] = text(p.model.clone());
        f.fields[Address as usize] = text(p.base_url.clone());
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

    pub fn switch(&mut self, driver: Driver) {
        if self.profile.driver == driver {
            return;
        }
        let old = self.profile.clone();
        let mut new = Profile::new(driver, old.id);
        new.name = self.value(Field::Name).into();
        new.capabilities = old.capabilities;
        if driver == Driver::Custom {
            new.http = Some(HttpMapping::simple("/generate"));
        }
        let existing = self.existing;
        let tab = self.tab;
        let changed_default = self.changed_default;
        let editing_meta = self.editing_meta;
        *self = Self::from(new, existing, self.default_for);
        self.changed_default = changed_default;
        self.tab = tab;
        self.editing_meta = editing_meta;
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
        p.credential = match self.auth {
            Auth::None => None,
            Auth::Environment => Some(Credential::Env(self.value(Field::Key).to_string())),
            Auth::File => Some(Credential::File(self.value(Field::Key).into())),
            Auth::Password => p
                .credential
                .filter(|v| matches!(v, Credential::Keychain(_))),
        };
        p
    }

    pub fn build(&self) -> std::result::Result<Profile, String> {
        use Field::*;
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

    pub fn add_model(&mut self, id: String, source: paida_generation::ModelSource) {
        let id = id.trim().to_owned();
        if id.is_empty() || self.profile.models.iter().any(|m| m.id == id) {
            return;
        }
        let modality = if self.profile.capabilities.iter().any(|c| c.video())
            && !self.profile.capabilities.iter().any(|c| !c.video())
        {
            paida_generation::ModelModality::Video
        } else {
            paida_generation::ModelModality::Image
        };
        let caps = if self.profile.capabilities.is_empty() {
            vec![paida_generation::Capability::Image]
        } else {
            self.profile.capabilities.clone()
        };
        let unlisted = !self.catalog_models.is_empty()
            && !self.catalog_models.iter().any(|c| c.id == id);
        self.profile.models.push(ModelEntry {
            id: id.clone(),
            label: id.clone(),
            modality,
            source,
            capabilities: caps,
            audio_control: paida_generation::AudioControl::Unknown,
            aspect_ratios: vec![],
            resolutions: vec![],
            image_profiles: vec![],
            edit_profiles: vec![],
            durations: vec![],
            max_input_images: None,
            max_input_videos: None,
            unlisted,
        });
        if self.profile.model.trim().is_empty() {
            self.profile.model = id.clone();
            self.fields[Field::Model as usize] = text(id);
        }
        self.selected_model = self.profile.models.len().saturating_sub(1);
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
        if self.editing_model.is_some() {
            self.editing_model = None;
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
