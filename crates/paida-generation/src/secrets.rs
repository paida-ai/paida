use super::Result;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use zeroize::Zeroizing;

/// A credential reference stays in the operator's device settings, not in
/// canvas files, tool responses, logs, provider history or request templates.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Credential {
    Env(String),
    File(PathBuf),
    Keychain(String),
}
impl Credential {
    pub(crate) fn validate(&self) -> Result<()> {
        match self {
            Self::Env(name)
                if !name.is_empty()
                    && name.len() <= 128
                    && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') =>
            {
                Ok(())
            }
            Self::Keychain(id)
                if !id.is_empty()
                    && id.len() <= 128
                    && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') =>
            {
                Ok(())
            }
            Self::File(path) if path.is_absolute() => Ok(()),
            _ => Err("无效的服务凭据引用".into()),
        }
    }
    pub(crate) fn read(&self) -> Result<Zeroizing<String>> {
        self.validate()?;
        let value = match self {
            Self::Env(name) => std::env::var(name).map_err(|_| "未设置此生成服务的密钥环境变量")?,
            Self::File(path) => {
                if !fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 16384) {
                    return Err("服务凭据文件不存在或格式错误".into());
                }
                fs::read_to_string(path).map_err(|_| "服务凭据不可读")?
            }
            Self::Keychain(id) => read_key(id)?,
        };
        let secret = Zeroizing::new(value);
        if secret.trim().is_empty() || secret.len() > 16384 {
            return Err("服务密钥为空或长度无效".into());
        }
        Ok(secret)
    }
    pub(crate) fn create(value: &str) -> Result<Self> {
        if value.trim().is_empty() || value.len() > 16384 || value.trim().contains(['\n', '\r']) {
            return Err("服务密钥格式无效".into());
        }
        let id = super::settings::nonce()?;
        put_key(&id, value.trim())?;
        Ok(Self::Keychain(id))
    }
    pub(crate) fn remove(&self) -> Result<()> {
        if let Self::Keychain(id) = self {
            delete_key(id)?;
        }
        Ok(())
    }
}
#[cfg(feature = "desktop-keys")]
fn entry(id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new("ai.paida.generation", id)
        .map_err(|_| "系统凭据管理器不可用，可改用环境变量或密钥文件".into())
}
#[cfg(feature = "desktop-keys")]
fn put_key(id: &str, value: &str) -> Result<()> {
    entry(id)?
        .set_password(value)
        .map_err(|_| "系统凭据管理器写入失败，可改用环境变量或密钥文件".into())
}
#[cfg(feature = "desktop-keys")]
fn read_key(id: &str) -> Result<String> {
    entry(id)?
        .get_password()
        .map_err(|_| "无法访问系统凭据，请检查授权或重新录入密钥".into())
}
#[cfg(feature = "desktop-keys")]
fn delete_key(id: &str) -> Result<()> {
    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("设置已更新，请在系统凭据管理器中清理旧密钥".into()),
    }
}
#[cfg(not(feature = "desktop-keys"))]
fn read_key(_: &str) -> Result<String> {
    Err("独立服务请使用密钥文件或环境变量".into())
}
#[cfg(not(feature = "desktop-keys"))]
fn put_key(_: &str, _: &str) -> Result<()> {
    Err("此运行方式无法写入系统凭据".into())
}
#[cfg(not(feature = "desktop-keys"))]
fn delete_key(_: &str) -> Result<()> {
    Err("此运行方式无法删除系统凭据".into())
}
