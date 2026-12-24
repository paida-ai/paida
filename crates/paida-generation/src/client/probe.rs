//! Connectivity and `/models` catalog probing with RAII in-flight deduplication
//! and bounded exponential failure backoff (5s -> 10s -> 20s -> 40s -> 80s).
use super::{ErrorKind, GenError, Wire, event_loop};
use crate::{Driver, Profile, Result};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, atomic::AtomicBool},
    time::{Duration, Instant},
};
use tokio::{sync::Notify, time::timeout};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatalogModel {
    pub id: String,
    pub display_name: Option<String>,
    pub owned_by: Option<String>,
    pub discovered: Option<crate::ModelEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogProbe {
    pub status: u16,
    pub message: String,
    pub models: Vec<CatalogModel>,
    pub hint: Option<String>,
}

struct ProbeCache {
    inflight: HashMap<String, Arc<Notify>>,
    backoff: HashMap<String, (u32, Instant)>,
}

fn probe_cache() -> &'static Mutex<ProbeCache> {
    static CACHE: OnceLock<Mutex<ProbeCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(ProbeCache {
            inflight: HashMap::new(),
            backoff: HashMap::new(),
        })
    })
}

fn probe_key(profile: &Profile) -> String {
    format!(
        "{}\0{}\0{:?}",
        profile.id,
        profile.base_url.trim_end_matches('/'),
        profile.driver
    )
}

/// Ensures `inflight` entries are always removed and waiters notified even on
/// early returns (e.g. `event_loop()` failure) or panics.
struct InflightGuard {
    key: String,
    active: bool,
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        if let Ok(mut cache) = probe_cache().lock()
            && let Some(notify) = cache.inflight.remove(&self.key)
        {
            notify.notify_waiters();
        }
    }
}

pub fn probe_catalog(
    profile: &Profile,
    temporary_key: Option<&str>,
) -> std::result::Result<CatalogProbe, GenError> {
    crate::validate_profile(profile).map_err(|m| GenError::rejected("invalid_profile", m))?;
    if profile.driver == Driver::Plugin && !profile.enabled {
        return Err(GenError::rejected(
            "service_disabled",
            "插件服务已停用，未发送网络请求",
        ));
    }
    let key = probe_key(profile);
    {
        let mut cache = probe_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, until)) = cache.backoff.get(&key)
            && *until > Instant::now()
            && temporary_key.is_none()
        {
            let secs = until
                .saturating_duration_since(Instant::now())
                .as_secs()
                .max(1);
            return Err(GenError::unknown(
                "probe_backoff",
                format!("上次探测失败，请等待 {secs} 秒后重试"),
            ));
        }
        if cache.inflight.contains_key(&key) {
            return Err(GenError::unknown(
                "probe_inflight",
                "正在检查该服务连接，请稍候",
            ));
        }
        cache.inflight.insert(key.clone(), Arc::new(Notify::new()));
    }
    let mut guard = InflightGuard {
        key: key.clone(),
        active: true,
    };

    let result: std::result::Result<CatalogProbe, GenError> = (|| {
        if profile.driver == Driver::Plugin {
            let stop = AtomicBool::new(false);
            let entries = crate::plugin::fetch_models_checked(profile, temporary_key, &stop)?;
            let models: Vec<CatalogModel> = entries
                .into_iter()
                .map(|m| {
                    let trimmed = m.label.trim();
                    let display_name = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                    let id = m.id.clone();
                    CatalogModel {
                        display_name,
                        id,
                        owned_by: None,
                        discovered: Some(m),
                    }
                })
                .collect();
            let message = if !models.is_empty() {
                if models.iter().any(|m| m.id == profile.model) {
                    "已连接，找到指定模型".into()
                } else {
                    format!("已连接，返回 {} 个模型", models.len())
                }
            } else {
                "已连接，未提交生成".into()
            };
            return Ok(CatalogProbe {
                status: 200,
                message,
                models,
                hint: None,
            });
        }
        let rt = event_loop()?;
        rt.block_on(async {
            let wire = Wire::new(
                profile,
                false,
                &|_| {},
                temporary_key,
                None,
                String::new(),
                None,
                None,
            )?;
            let path = match profile.driver {
                Driver::Openai | Driver::Tela => "/v1/models",
                Driver::Comfyui => "/system_stats",
                Driver::Custom => {
                    if let Some(check) = profile.http.as_ref().and_then(|s| s.check_path.as_deref())
                    {
                        check
                    } else {
                        return Ok(CatalogProbe {
                            status: 0,
                            message: "映射未设置 check_path，配置检查通过，未发送网络请求".into(),
                            models: vec![],
                            hint: None,
                        });
                    }
                }
                Driver::Plugin => unreachable!(),
            };
            let mut req = wire
                .get(path)
                .map_err(|m| GenError::rejected("invalid_path", m))?;
            if matches!(profile.driver, Driver::Openai | Driver::Tela)
                && (profile.auth_header.eq_ignore_ascii_case("x-api-key")
                    || profile.chat_protocol == Some(crate::chat::ChatProtocol::AnthropicMessages)
                    || (profile.chat_protocol.is_none()
                        && profile.models.iter().any(|m| {
                            m.enabled
                                && m.text_model.as_ref().is_some_and(|t| {
                                    t.protocol == crate::chat::ChatProtocol::AnthropicMessages
                                })
                        })))
            {
                req = req.header("anthropic-version", "2023-06-01");
            }
            let res = timeout(Duration::from_secs(12), wire.metadata_checked(req))
                .await
                .map_err(|_| GenError::unknown("timeout", "连接测试超时"))??;
            let mut models = Vec::new();
            if let Some(arr) = res.get("data").and_then(Value::as_array) {
                for item in arr {
                    if let Some(id) = item["id"].as_str().filter(|s| !s.is_empty()) {
                        let display_name = item["display_name"]
                            .as_str()
                            .or_else(|| item["label"].as_str())
                            .or_else(|| item["displayName"].as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned);
                        let discovered =
                            crate::settings::parse_catalog_media_entry(item, profile.driver);
                        models.push(CatalogModel {
                            id: id.to_owned(),
                            display_name,
                            owned_by: item["owned_by"].as_str().map(str::to_owned),
                            discovered,
                        });
                    }
                }
            }
            let message = if !models.is_empty() {
                if models.iter().any(|m| m.id == profile.model) {
                    "已连接，找到指定模型".into()
                } else {
                    format!("已连接，返回 {} 个模型", models.len())
                }
            } else {
                "已连接，未提交生成".into()
            };
            Ok(CatalogProbe {
                status: 200,
                message,
                models,
                hint: None,
            })
        })
    })();

    guard.active = false;
    let mut cache = probe_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(notify) = cache.inflight.remove(&key) {
        notify.notify_waiters();
    }
    match &result {
        Ok(_) => {
            cache.backoff.remove(&key);
        }
        Err(err) if err.kind == ErrorKind::Unknown && err.status != Some(401) => {
            let step = cache.backoff.get(&key).map_or(0, |(n, _)| (*n + 1).min(4));
            let delay = (5u64 << step).min(80);
            cache
                .backoff
                .insert(key, (step, Instant::now() + Duration::from_secs(delay)));
        }
        _ => {}
    }
    result
}

pub fn probe(profile: &Profile, temporary_key: Option<&str>) -> Result<String> {
    probe_catalog(profile, temporary_key)
        .map(|p| p.message)
        .map_err(|e| e.message)
}
