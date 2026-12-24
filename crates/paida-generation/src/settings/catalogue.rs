//! Persisted device-local `Settings`, atomic `generation.json` I/O, and
//! capability/model resolution via `Catalogue`.
use super::{Capability, Profile, validate_profile};
use crate::{Credential, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn version() -> u32 {
    1
}

pub(crate) fn nonce() -> Result<String> {
    let mut buf = [0u8; 16];
    getrandom::fill(&mut buf).map_err(|_| "无法分配标识")?;
    Ok(buf.iter().map(|v| format!("{v:02x}")).collect())
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default)]
    pub services: Vec<Profile>,
    #[serde(default)]
    pub defaults: BTreeMap<Capability, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            services: vec![],
            defaults: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 || self.services.len() > 128 {
            return Err("配置版本不兼容或超过 128 个服务".into());
        }
        let mut ids = HashSet::new();
        for p in &self.services {
            validate_profile(p).map_err(|e| format!("服务 {} · {e}", p.id))?;
            if !ids.insert(&p.id) {
                return Err("服务编号重复".into());
            }
        }
        for (cap, id) in &self.defaults {
            if !self
                .services
                .iter()
                .any(|p| p.id == *id && p.supports(*cap))
            {
                return Err(format!("{}的默认服务无效", cap.label()));
            }
        }
        Ok(())
    }
}

pub fn config_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("PAIDA_GENERATION_CONFIG") {
        let p = PathBuf::from(path);
        return p
            .is_absolute()
            .then_some(p)
            .ok_or_else(|| "PAIDA_GENERATION_CONFIG 需要绝对路径".into());
    }
    #[cfg(target_os = "windows")]
    let dir = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let dir =
        std::env::var_os("HOME").map(|s| PathBuf::from(s).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|s| PathBuf::from(s).join(".config")));
    Ok(dir
        .ok_or("找不到系统配置目录")?
        .join("Paida")
        .join("generation.json"))
}

#[derive(Clone, Default)]
pub struct Catalogue {
    settings: Settings,
    pub issue: Option<String>,
    pub managed: bool,
}

impl Catalogue {
    pub fn read() -> Self {
        let managed = std::env::var_os("PAIDA_GENERATION_CONFIG").is_some();
        let load = || {
            let p = config_path()?;
            if !p.exists() && !managed {
                return Ok(Self::default());
            }
            Self::from_path(&p, managed)
        };
        load().unwrap_or_else(|message| Self {
            managed,
            issue: Some(message),
            ..Default::default()
        })
    }

    pub fn from_path(file: &Path, managed: bool) -> Result<Self> {
        let md = fs::metadata(file).map_err(|_| "服务设置文件不可读")?;
        if !md.is_file() || md.len() > 8 * 1024 * 1024 {
            return Err("服务配置不是普通文件或超过 8 MiB".into());
        }
        let bytes = fs::read(file).map_err(|_| "读取服务设置失败")?;
        let settings = serde_json::from_slice(&bytes).map_err(|e| {
            format!(
                "服务配置无效，请检查第 {} 行和第 {} 列",
                e.line(),
                e.column()
            )
        })?;
        let mut c = Self::new(settings)?;
        c.managed = managed;
        Ok(c)
    }

    pub fn new(settings: Settings) -> Result<Self> {
        settings.validate()?;
        Ok(Self {
            settings,
            ..Default::default()
        })
    }

    pub fn profiles(&self) -> &[Profile] {
        &self.settings.services
    }

    pub fn resolve(&self, cap: Capability, id: Option<&str>) -> Result<&Profile> {
        if self.issue.is_some() {
            return Err("生成服务配置无效，请在设备上检查".into());
        }
        let wanted = id.or_else(|| self.settings.defaults.get(&cap).map(String::as_str));
        self.profiles()
            .iter()
            .find(|p| p.supports(cap) && wanted.is_none_or(|v| p.id == v))
            .ok_or_else(|| {
                format!(
                    "没有可用的{}服务，请检查服务配置或切换生成方式",
                    cap.label()
                )
            })
    }

    /// Resolve both service and model for `cap` with explicit mismatch errors.
    pub fn resolve_model(
        &self,
        cap: Capability,
        service_id: Option<&str>,
        model_id: Option<&str>,
    ) -> Result<(&Profile, super::ModelEntry)> {
        if self.issue.is_some() {
            return Err("生成服务配置无效，请在设备上检查".into());
        }
        let profile = if let Some(sid) = service_id.map(str::trim).filter(|s| !s.is_empty()) {
            let found = self
                .profiles()
                .iter()
                .find(|p| p.id == sid)
                .ok_or_else(|| format!("找不到服务 {sid}"))?;
            if !found.enabled {
                return Err(format!("服务 {sid} 已停用，不支持{}", cap.label()));
            }
            if !found.supports(cap) {
                return Err(format!("服务 {sid} 不支持{}", cap.label()));
            }
            found
        } else {
            self.resolve(cap, None)?
        };
        let model = profile.select_model(cap, model_id)?;
        Ok((profile, model))
    }

    pub fn summaries(&self) -> Vec<Value> {
        self.profiles()
            .iter()
            .filter(|v| v.enabled)
            .map(Profile::summary)
            .collect()
    }

    pub fn default_ids(&self) -> BTreeMap<Capability, String> {
        Capability::ALL
            .into_iter()
            .filter_map(|cap| Some((cap, self.resolve(cap, None).ok()?.id.clone())))
            .collect()
    }

    fn writable(&self) -> Result<()> {
        if self.managed {
            return Err("服务由部署配置管理，无法在桌面修改".into());
        }
        if self.issue.is_some() {
            return Err("请先修复服务设置文件，再保存修改".into());
        }
        Ok(())
    }

    pub fn save(
        &mut self,
        mut profile: Profile,
        new_key: Option<&str>,
        make_default: Option<bool>,
    ) -> Result<()> {
        self.writable()?;
        let mut next = self.settings.clone();
        let index = next.services.iter().position(|p| p.id == profile.id);
        let old = index.and_then(|i| next.services[i].credential.clone());
        if let Some(i) = index
            && next.services[i].base_url != profile.base_url
            && old.is_some()
            && old == profile.credential
            && new_key.is_none()
        {
            return Err("更改服务地址后请重新指定凭据".into());
        }
        if let Some(key) = new_key {
            profile.credential = Some(Credential::create(key)?);
        }
        let updated = profile.credential.clone();
        next.defaults.retain(|cap, v| {
            v != &profile.id || (profile.supports(*cap) && make_default != Some(false))
        });
        if make_default == Some(true) && profile.enabled {
            for cap in &profile.capabilities {
                if profile.supports(*cap) {
                    next.defaults.insert(*cap, profile.id.clone());
                }
            }
        }
        if let Some(i) = index {
            next.services[i] = profile;
        } else {
            next.services.push(profile);
        }
        if let Err(err) = self.commit(next) {
            if new_key.is_some()
                && let Some(cred) = updated
            {
                let _ = cred.remove();
            }
            return Err(err);
        }
        self.remove_unused(old)
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        self.writable()?;
        let mut next = self.settings.clone();
        let i = next
            .services
            .iter()
            .position(|p| p.id == id)
            .ok_or("找不到服务")?;
        let old = next.services.remove(i).credential;
        next.defaults.retain(|_, v| v != id);
        self.commit(next)?;
        self.remove_unused(old)
    }

    fn remove_unused(&self, old: Option<Credential>) -> Result<()> {
        if let Some(cred) = old
            && !self
                .profiles()
                .iter()
                .any(|p| p.credential.as_ref() == Some(&cred))
        {
            cred.remove()?;
        }
        Ok(())
    }

    fn commit(&mut self, next: Settings) -> Result<()> {
        next.validate()?;
        let path = config_path()?;
        let dir = path.parent().ok_or("配置路径无效")?;
        fs::create_dir_all(dir).map_err(|_| "无法创建服务设置目录")?;
        let temp = dir.join(format!("generation-{}.tmp", nonce()?));
        let raw = serde_json::to_vec_pretty(&next).map_err(|_| "服务设置无法序列化")?;
        if raw.len() > 8 * 1024 * 1024 {
            return Err("服务设置总大小超过 8 MiB".into());
        }
        let mut builder = fs::OpenOptions::new();
        builder.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            builder.mode(0o600);
        }
        let result = builder
            .open(&temp)
            .and_then(|mut file| {
                file.write_all(&raw)?;
                file.sync_all()
            })
            .and_then(|_| fs::rename(&temp, &path));
        if result.is_err() {
            let _ = fs::remove_file(temp);
            return Err("无法写入服务设置，原配置保留".into());
        }
        self.settings = next;
        Ok(())
    }
}
