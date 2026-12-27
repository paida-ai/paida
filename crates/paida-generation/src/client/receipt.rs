//! Pure-Rust SHA-256 (FIPS 180-4) for Idempotency-Key and account hashes,
//! plus atomic 0600 task receipts stored outside project folders.
//! Receipts never store URLs, prompts, or credentials.
use crate::{Capability, Dimensions, Driver, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

pub fn idempotency_key(
    service_id: &str,
    model: &str,
    capability: Capability,
    prompt: &str,
    size: Option<Dimensions>,
    seconds: Option<u32>,
    seed: Option<u32>,
    image_bytes: &[Vec<u8>],
) -> String {
    idempotency_key_with_extras(
        service_id,
        model,
        capability,
        prompt,
        size,
        seconds,
        seed,
        image_bytes,
        None,
        None,
        None,
    )
}

/// Computes an idempotency key that preserves legacy v1 hashes when all optional
/// media parameters (`aspect_ratio`, `resolution`, `generate_audio`) are omitted.
#[allow(clippy::too_many_arguments)]
pub fn idempotency_key_with_extras(
    service_id: &str,
    model: &str,
    capability: Capability,
    prompt: &str,
    size: Option<Dimensions>,
    seconds: Option<u32>,
    seed: Option<u32>,
    image_bytes: &[Vec<u8>],
    aspect_ratio: Option<&str>,
    resolution: Option<&str>,
    generate_audio: Option<bool>,
) -> String {
    let mut payload = Vec::new();
    for part in [service_id, model, capability.receipt_tag_v1(), prompt] {
        payload.extend_from_slice(&(part.len() as u64).to_be_bytes());
        payload.extend_from_slice(part.as_bytes());
    }
    if let Some(d) = size {
        payload.extend_from_slice(&d.width.to_be_bytes());
        payload.extend_from_slice(&d.height.to_be_bytes());
    }
    payload.extend_from_slice(&seconds.unwrap_or(0).to_be_bytes());
    payload.extend_from_slice(&seed.unwrap_or(0).to_be_bytes());
    payload.extend_from_slice(&(image_bytes.len() as u64).to_be_bytes());
    for img in image_bytes {
        payload.extend_from_slice(sha256_hex(img).as_bytes());
    }
    let ratio = aspect_ratio.map(str::trim).filter(|s| !s.is_empty());
    let res = resolution.map(str::trim).filter(|s| !s.is_empty());
    if ratio.is_some() || res.is_some() || generate_audio.is_some() {
        payload.extend_from_slice(b"paida-idem-extras-v1");
        for opt in [ratio, res] {
            match opt {
                Some(s) => {
                    payload.push(1);
                    payload.extend_from_slice(&(s.len() as u64).to_be_bytes());
                    payload.extend_from_slice(s.as_bytes());
                }
                None => payload.push(0),
            }
        }
        payload.push(match generate_audio {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        });
    }
    sha256_hex(&payload)
}

pub fn account_hash(base_url: &str, auth_header: &str, secret_tag: &str) -> String {
    let joined = format!("{base_url}\0{auth_header}\0{secret_tag}");
    sha256_hex(joined.as_bytes())[..16].to_owned()
}

pub fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptStatus {
    Submitted,
    Polling,
    Succeeded,
    Failed,
    NeedsReconciliation,
}

/// Persisted locally before polling. ComfyUI jobs remain pending through
/// download so that an interrupted transfer can resume without resubmission.
/// Never stores URLs, prompts, API keys, or response bodies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub external_id: String,
    pub service_id: String,
    pub model: String,
    pub driver: Driver,
    pub account_hash: String,
    pub idempotency_key: String,
    pub status: ReceiptStatus,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub consecutive_unknown: u32,
    #[serde(default)]
    pub needs_reconciliation: bool,
    pub created_epoch_s: u64,
    pub updated_epoch_s: u64,
}

pub fn receipts_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("PAIDA_RECEIPTS_PATH") {
        let p = PathBuf::from(path);
        return p
            .is_absolute()
            .then_some(p)
            .ok_or_else(|| "PAIDA_RECEIPTS_PATH 需要绝对路径".into());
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
        .join("receipts.json"))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptStore {
    #[serde(default = "version_one")]
    pub version: u32,
    #[serde(default)]
    pub receipts: Vec<Receipt>,
}

fn version_one() -> u32 {
    1
}

impl Default for ReceiptStore {
    fn default() -> Self {
        Self {
            version: version_one(),
            receipts: Vec::new(),
        }
    }
}

impl ReceiptStore {
    const MAX_BYTES: usize = 4 * 1024 * 1024;

    pub fn load(path: &Path) -> Self {
        Self::read_checked(path).unwrap_or_default()
    }

    pub(super) fn read_checked(path: &Path) -> Result<Self> {
        match fs::symlink_metadata(path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(md) if md.is_file() && md.len() <= Self::MAX_BYTES as u64 => {}
            _ => return Err("无法访问本机任务回执".into()),
        }
        let bytes = fs::read(path).map_err(|_| "无法读取本机任务回执")?;
        let store: Self = serde_json::from_slice(&bytes).map_err(|_| "本机任务回执格式无效")?;
        if store.version != version_one() {
            return Err("本机任务回执版本不兼容".into());
        }
        Ok(store)
    }

    // Each atomic replace changes the receipts file's identity. Serialize
    // reads and updates on a stable sibling shared by all provider workers.
    fn lock_for_update(path: &Path) -> Result<fs::File> {
        let dir = path.parent().ok_or("任务回执路径无效")?;
        let mut name = path.file_name().ok_or("任务回执路径无效")?.to_owned();
        name.push(".lock");
        let sidecar = dir.join(name);
        fs::create_dir_all(dir).map_err(|_| "无法创建任务回执目录")?;
        if fs::symlink_metadata(&sidecar).is_ok_and(|md| !md.is_file()) {
            return Err("任务回执锁路径无效".into());
        }
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(sidecar).map_err(|_| "无法打开任务回执锁")?;
        file.lock().map_err(|_| "无法锁定任务回执")?;
        Ok(file)
    }

    pub(super) fn update(path: &Path, edit: impl FnOnce(&mut Self) -> bool) -> Result<()> {
        let _lock = Self::lock_for_update(path)?;
        let mut store = Self::read_checked(path)?;
        if edit(&mut store) {
            store.write_atomic(path)?;
        }
        Ok(())
    }

    /// Remove one receipt without discarding another worker's latest update.
    pub fn remove_saved(path: &Path, service_id: &str, external_id: &str) -> Result<()> {
        Self::update(path, |store| {
            let old_len = store.receipts.len();
            store.remove(service_id, external_id);
            store.receipts.len() != old_len
        })
    }

    pub fn upsert(&mut self, receipt: Receipt) {
        if let Some(slot) = self
            .receipts
            .iter_mut()
            .find(|r| r.external_id == receipt.external_id && r.service_id == receipt.service_id)
        {
            *slot = receipt;
        } else {
            self.receipts.push(receipt);
            if self.receipts.len() > 500 {
                self.receipts.remove(0);
            }
        }
    }

    pub fn get(&self, service_id: &str, external_id: &str) -> Option<&Receipt> {
        self.receipts
            .iter()
            .find(|r| r.service_id == service_id && r.external_id == external_id)
    }

    pub fn remove(&mut self, service_id: &str, external_id: &str) {
        self.receipts
            .retain(|r| !(r.service_id == service_id && r.external_id == external_id));
    }

    pub fn pending(&self) -> Vec<&Receipt> {
        self.receipts
            .iter()
            .filter(|r| {
                matches!(
                    r.status,
                    ReceiptStatus::Submitted
                        | ReceiptStatus::Polling
                        | ReceiptStatus::NeedsReconciliation
                )
            })
            .collect()
    }

    /// Atomic `0600` write using sibling temp file + `sync_all` + rename.
    pub fn save(&self, path: &Path) -> Result<()> {
        let _lock = Self::lock_for_update(path)?;
        Self::read_checked(path)?;
        self.write_atomic(path)
    }

    fn write_atomic(&self, path: &Path) -> Result<()> {
        let dir = path.parent().ok_or("任务凭据路径无效")?;
        fs::create_dir_all(dir).map_err(|_| "无法创建任务凭据目录")?;
        let raw = serde_json::to_vec_pretty(self).map_err(|_| "任务凭据序列化失败")?;
        if raw.len() > Self::MAX_BYTES {
            return Err("任务凭据文件超出限制".into());
        }
        let temp = dir.join(format!("receipts-{}.tmp", crate::settings::nonce()?));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let outcome = opts
            .open(&temp)
            .and_then(|mut f| {
                f.write_all(&raw)?;
                f.sync_all()
            })
            .and_then(|_| fs::rename(&temp, path));
        if outcome.is_err() {
            let _ = fs::remove_file(temp);
            return Err("无法写入任务凭据文件".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod checks;
