use super::Result;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use zeroize::Zeroizing;

/// Operational status of a configured credential without exposing secret values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialStatus {
    None,
    Available,
    KeychainUnavailable,
    CredentialUnreadable,
    MissingEnv,
    MissingFile,
}

impl CredentialStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "无需凭据",
            Self::Available => "凭据就绪",
            Self::KeychainUnavailable => "系统钥匙串已锁定或不可用",
            Self::CredentialUnreadable => "单条凭据损坏或缺失，需重新录入",
            Self::MissingEnv => "缺少密钥环境变量",
            Self::MissingFile => "密钥文件不存在或不可读",
        }
    }
    pub fn usable(self) -> bool {
        matches!(self, Self::None | Self::Available)
    }
}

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

    /// Distinguish locked/unavailable keychain from a single unreadable entry.
    /// Never degrades to plaintext storage under any failure mode.
    pub fn status(&self) -> CredentialStatus {
        if self.validate().is_err() {
            return CredentialStatus::CredentialUnreadable;
        }
        match self {
            Self::Env(name) => match std::env::var(name) {
                Ok(v) if !v.trim().is_empty() && v.len() <= 16384 => CredentialStatus::Available,
                Ok(_) => CredentialStatus::CredentialUnreadable,
                Err(_) => CredentialStatus::MissingEnv,
            },
            Self::File(path) => {
                if !fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 16384) {
                    return CredentialStatus::MissingFile;
                }
                match fs::read_to_string(path) {
                    Ok(v) if !v.trim().is_empty() && v.len() <= 16384 => {
                        CredentialStatus::Available
                    }
                    _ => CredentialStatus::CredentialUnreadable,
                }
            }
            Self::Keychain(id) => match read_key_status(id) {
                Ok(secret) => {
                    let s = Zeroizing::new(secret);
                    if s.trim().is_empty() || s.len() > 16384 {
                        CredentialStatus::CredentialUnreadable
                    } else {
                        CredentialStatus::Available
                    }
                }
                Err(status) => status,
            },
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
            Self::Keychain(id) => {
                read_key_status(id).map_err(|status| status.label().to_owned())?
            }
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
fn entry(id: &str) -> std::result::Result<keyring::Entry, CredentialStatus> {
    keyring::Entry::new("ai.paida.generation", id)
        .map_err(|_| CredentialStatus::KeychainUnavailable)
}

#[cfg(feature = "desktop-keys")]
fn map_keyring_error(err: keyring::Error) -> CredentialStatus {
    match err {
        keyring::Error::PlatformFailure(_) | keyring::Error::NoStorageAccess(_) => {
            CredentialStatus::KeychainUnavailable
        }
        keyring::Error::NoEntry
        | keyring::Error::BadEncoding(_)
        | keyring::Error::TooLong(_, _)
        | keyring::Error::Invalid(_, _)
        | keyring::Error::Ambiguous(_) => CredentialStatus::CredentialUnreadable,
        _ => CredentialStatus::KeychainUnavailable,
    }
}

#[cfg(feature = "desktop-keys")]
fn put_key(id: &str, value: &str) -> Result<()> {
    entry(id)
        .map_err(|s| s.label().to_owned())?
        .set_password(value)
        .map_err(|err| match map_keyring_error(err) {
            CredentialStatus::KeychainUnavailable => {
                "系统凭据管理器已锁定或不可用，可改用环境变量或密钥文件".into()
            }
            CredentialStatus::CredentialUnreadable => "系统凭据写入格式无效，请检查密钥内容".into(),
            _ => "系统凭据管理器写入失败，可改用环境变量或密钥文件".into(),
        })
}

#[cfg(feature = "desktop-keys")]
fn read_key_status(id: &str) -> std::result::Result<String, CredentialStatus> {
    entry(id)?.get_password().map_err(map_keyring_error)
}

#[cfg(feature = "desktop-keys")]
fn delete_key(id: &str) -> Result<()> {
    match entry(id)
        .map_err(|s| s.label().to_owned())?
        .delete_credential()
    {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("设置已更新，请在系统凭据管理器中清理旧密钥".into()),
    }
}

#[cfg(not(feature = "desktop-keys"))]
fn read_key_status(_: &str) -> std::result::Result<String, CredentialStatus> {
    Err(CredentialStatus::KeychainUnavailable)
}

#[cfg(not(feature = "desktop-keys"))]
fn put_key(_: &str, _: &str) -> Result<()> {
    Err("此运行方式无法写入系统凭据".into())
}

#[cfg(not(feature = "desktop-keys"))]
fn delete_key(_: &str) -> Result<()> {
    Err("此运行方式无法删除系统凭据".into())
}
