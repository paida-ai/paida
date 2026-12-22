use paida_generation::{Credential, Dimensions, Driver, HttpMapping, Profile, Workflow};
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
    Size,
}
#[derive(Clone, Copy, PartialEq)]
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
    pub fn from(profile: Profile, existing: bool, default_for: bool) -> Self {
        use Field::*;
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
        *self = Self::from(new, existing, self.default_for);
        self.changed_default = changed_default;
        self.tab = tab;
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
    pub fn build(&self) -> std::result::Result<Profile, String> {
        use Field::*;
        let mut p = self.profile.clone();
        p.name = self.value(Name).to_owned();
        p.model = self.value(Model).to_owned();
        p.base_url = self.value(Address).trim_end_matches('/').to_owned();
        p.credential = match self.auth {
            Auth::None => None,
            Auth::Environment => Some(Credential::Env(self.value(Key).to_string())),
            Auth::File => Some(Credential::File(self.value(Key).into())),
            Auth::Password => p
                .credential
                .filter(|v| matches!(v, Credential::Keychain(_))),
        };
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
}
