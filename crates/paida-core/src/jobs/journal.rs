//! Device-local persisted task journal (`tasks.json`, Unix `0600`).
//! Never stores API keys, auth headers, URLs, response bodies, or host paths.
//! Never enters project directories or `main.canvas.json`.
use crate::{
    canvas::Id,
    generation::{Capability, sha256_hex},
    jobs::Receipt,
    project::uid,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_ENTRIES: usize = 200;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const JOURNAL_VERSION: u32 = 1;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskScope {
    CanvasNode,
    StandaloneCreation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginalRef {
    pub node_id: Id,
    #[serde(with = "crate::project::paths")]
    pub path: PathBuf,
}

/// Persisted record for an external generation task.
/// `originals` and `prior` are strictly project-relative paths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalEntry {
    pub task_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_key: Option<String>,
    pub scope: TaskScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability: Option<Capability>,
    pub service_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(default)]
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub originals: Vec<OriginalRef>,
    /// IDs only. No source bodies, draft text, or derived prompt in device history.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_sources: Vec<Id>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::project::paths::optional"
    )]
    pub prior: Option<PathBuf>,
    #[serde(default)]
    pub previous_prompt: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_node_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_take_id: Option<Id>,
    #[serde(default)]
    pub message: String,
    pub created_epoch_s: u64,
    pub updated_epoch_s: u64,
}

impl JournalEntry {
    pub fn is_pending(&self) -> bool {
        matches!(
            self.status.as_str(),
            "running" | "stopping" | "interrupted" | "needs_reconciliation"
        )
    }

    pub fn is_recoverable(&self) -> bool {
        self.external_id.is_some()
            && matches!(
                self.status.as_str(),
                "interrupted" | "needs_reconciliation" | "cancelled"
            )
    }

    pub fn has_relative_paths(&self) -> bool {
        let ok = |p: &Path| {
            !p.is_absolute()
                && !p.components().any(|c| {
                    matches!(
                        c,
                        std::path::Component::ParentDir
                            | std::path::Component::Prefix(_)
                            | std::path::Component::RootDir
                    )
                })
        };
        self.prior.as_deref().is_none_or(ok) && self.originals.iter().all(|o| ok(&o.path))
    }

    pub fn to_receipt(&self) -> Receipt {
        let status = status_str(&self.status);
        let percent = if status == "completed" {
            Some(100)
        } else {
            None
        };
        Receipt {
            task_id: self.task_id,
            status,
            node_id: self.result_node_id.or(self.node_id),
            take_id: self.result_take_id,
            message: self.message.clone(),
            service_id: Some(self.service_id.clone()),
            external_id: self.external_id.clone(),
            percent,
            kind: self.kind.as_deref().and_then(kind_str),
            model_id: self.model_id.clone(),
            recoverable: self.is_recoverable(),
            created_epoch_s: self.created_epoch_s,
            updated_epoch_s: self.updated_epoch_s,
        }
    }
}

pub(crate) fn status_str(raw: &str) -> &'static str {
    match raw {
        "running" => "running",
        "stopping" => "stopping",
        "completed" => "completed",
        "cancelled" => "cancelled",
        "interrupted" => "interrupted",
        "needs_reconciliation" => "needs_reconciliation",
        "pending" => "pending",
        _ => "failed",
    }
}

pub(crate) fn kind_str(raw: &str) -> Option<&'static str> {
    match raw {
        "image" => Some("image"),
        "video" => Some("video"),
        "audio" => Some("audio"),
        "speech" => Some("speech"),
        "music" => Some("music"),
        "sound_effect" => Some("sound_effect"),
        "edit" => Some("edit"),
        "inpaint" => Some("inpaint"),
        "panorama" => Some("panorama"),
        "image_to_video" => Some("image_to_video"),
        "first_last_frame" => Some("first_last_frame"),
        "reference_to_video" => Some("reference_to_video"),
        _ => None,
    }
}

pub(crate) fn sanitize_message(raw: &str) -> String {
    let flat = raw.replace(['\r', '\n', '\t'], " ");
    let words: Vec<String> = flat
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(|token| {
            let trimmed = token.trim_matches(|c: char| {
                matches!(
                    c,
                    '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'
                )
            });
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("http://")
                || lower.starts_with("https://")
                || lower.contains("://")
            {
                "[URL]".into()
            } else if lower.starts_with("bearer:")
                || lower.starts_with("sk-")
                || lower.starts_with("aiza")
                || lower.starts_with("key-")
                || lower.starts_with("rk-")
                || lower.starts_with("ak-")
                || lower.starts_with("pk_")
            {
                "[REDACTED]".into()
            } else if trimmed.starts_with("/Users/")
                || trimmed.starts_with("/home/")
                || trimmed.starts_with("/tmp/")
                || trimmed.starts_with("/var/")
                || trimmed.starts_with("/etc/")
                || trimmed.starts_with("/private/")
                || trimmed.starts_with("\\\\")
                || (trimmed.len() >= 3
                    && trimmed.as_bytes()[0].is_ascii_alphabetic()
                    && trimmed.as_bytes()[1] == b':'
                    && matches!(trimmed.as_bytes()[2], b'\\' | b'/'))
            {
                "[PATH]".into()
            } else {
                token.to_owned()
            }
        })
        .collect();
    words.join(" ").chars().take(256).collect()
}

pub fn task_journal_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("PAIDA_TASK_JOURNAL_PATH") {
        let p = PathBuf::from(path);
        return p
            .is_absolute()
            .then_some(p)
            .ok_or_else(|| "PAIDA_TASK_JOURNAL_PATH 需要绝对路径".into());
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
        .join("tasks.json"))
}

pub fn project_key(root: &Path) -> String {
    let resolved = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    sha256_hex(resolved.to_string_lossy().as_bytes())[..16].to_owned()
}

fn version_one() -> u32 {
    JOURNAL_VERSION
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskJournal {
    #[serde(default = "version_one")]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<JournalEntry>,
}

impl Default for TaskJournal {
    fn default() -> Self {
        Self {
            version: JOURNAL_VERSION,
            entries: Vec::new(),
        }
    }
}

impl TaskJournal {
    pub fn load(path: &Path) -> Self {
        let Ok(md) = fs::metadata(path) else {
            return Self::default();
        };
        if !md.is_file() || md.len() > MAX_FILE_BYTES {
            return Self::default();
        }
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|j| j.version == JOURNAL_VERSION)
            .map(|mut j| {
                j.entries.retain(JournalEntry::has_relative_paths);
                j
            })
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if self.entries.iter().any(|e| !e.has_relative_paths()) {
            return Err("任务日志只允许保存项目相对路径".into());
        }
        let dir = path.parent().ok_or("任务日志路径无效")?;
        fs::create_dir_all(dir).map_err(|_| "无法创建任务日志目录")?;
        let raw = serde_json::to_vec_pretty(self).map_err(|_| "任务日志序列化失败")?;
        if raw.len() as u64 > MAX_FILE_BYTES {
            return Err("任务日志文件超出大小限制".into());
        }
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!("tasks-{}-{}-{seq}.tmp", std::process::id(), uid()));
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
            return Err("无法写入任务日志文件".into());
        }
        Ok(())
    }

    pub fn upsert(&mut self, mut entry: JournalEntry) {
        entry.message = sanitize_message(&entry.message);
        if let Some(slot) = self.entries.iter_mut().find(|e| e.task_id == entry.task_id) {
            *slot = entry;
        } else {
            self.entries.push(entry);
        }
        self.evict_excess();
    }

    fn evict_excess(&mut self) {
        while self.entries.len() > MAX_ENTRIES {
            let target = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.is_pending() && !e.is_recoverable())
                .min_by_key(|(_, e)| (e.updated_epoch_s, e.created_epoch_s, e.task_id))
                .map(|(i, _)| i)
                .or_else(|| {
                    self.entries
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, e)| (e.updated_epoch_s, e.created_epoch_s, e.task_id))
                        .map(|(i, _)| i)
                });
            let Some(idx) = target else { break };
            self.entries.remove(idx);
        }
    }

    pub fn get(&self, task_id: Id) -> Option<&JournalEntry> {
        self.entries.iter().find(|e| e.task_id == task_id)
    }

    pub fn get_mut(&mut self, task_id: Id) -> Option<&mut JournalEntry> {
        self.entries.iter_mut().find(|e| e.task_id == task_id)
    }

    pub fn remove(&mut self, task_id: Id) -> Option<JournalEntry> {
        let pos = self.entries.iter().position(|e| e.task_id == task_id)?;
        Some(self.entries.remove(pos))
    }

    pub fn for_project(&self, key: &str) -> Vec<&JournalEntry> {
        self.entries
            .iter()
            .filter(|e| e.scope == TaskScope::CanvasNode && e.project_key.as_deref() == Some(key))
            .collect()
    }

    pub fn standalone(&self) -> Vec<&JournalEntry> {
        self.entries
            .iter()
            .filter(|e| e.scope == TaskScope::StandaloneCreation)
            .collect()
    }
}

pub(crate) fn update_journal_entry(f: impl FnOnce(&mut TaskJournal) -> bool) {
    let Ok(path) = task_journal_path() else {
        return;
    };
    let mut journal = TaskJournal::load(&path);
    if f(&mut journal) {
        let _ = journal.save(&path);
    }
}

pub(crate) fn current_epoch_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
