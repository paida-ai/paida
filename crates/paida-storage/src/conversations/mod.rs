//! Device-only conversation persistence for the specialist agent (SQLite).
//! Never lives inside project folders or ZIP exports, never stores plaintext
//! project paths, secrets, headers, config, or raw media bytes.
use crate::uid;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

mod db;
mod path;
mod validate;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    User,
    Assistant,
    Tool,
}

impl Role {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }

    pub(crate) fn from_db(raw: &str) -> Option<Self> {
        match raw {
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            "tool" => Some(Self::Tool),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Streaming,
    #[default]
    Complete,
    Stopped,
    Failed,
    Interrupted,
}

impl Delivery {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Streaming => "streaming",
            Self::Complete => "complete",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }

    pub(crate) fn from_db(raw: &str) -> Option<Self> {
        match raw {
            "streaming" => Some(Self::Streaming),
            "complete" => Some(Self::Complete),
            "stopped" => Some(Self::Stopped),
            "failed" => Some(Self::Failed),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub node_id: u64,
    pub title: String,
    pub kind: String,
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub call_id: String,
    pub name: String,
    pub arguments: Value,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub id: u64,
    /// Origin of an assistant proposal. Legacy turns always belong to the main canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_id: Option<u64>,
    pub role: Role,
    pub text: String,
    #[serde(default)]
    pub refs: Vec<Reference>,
    pub state: Delivery,
    #[serde(default)]
    pub proposals: Vec<Proposal>,
    pub created_ms: u64,
}

/// The existing action column holds a plain list for the main canvas.
/// Scope secondary turns locally, outside model-provided tool arguments.
#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum StoredActions<T> {
    Main(T),
    Canvas { canvas_id: u64, proposals: T },
}

impl Message {
    pub fn new(role: Role, text: String) -> Self {
        Self {
            id: uid(),
            canvas_id: None,
            role,
            text,
            refs: Vec::new(),
            state: Delivery::Complete,
            proposals: Vec::new(),
            created_ms: now_ms(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thread {
    pub id: u64,
    pub title: String,
    pub service: String,
    pub model: String,
    #[serde(default)]
    pub messages: Vec<Message>,
    pub version: u64,
    pub updated_ms: u64,
}

impl Thread {
    pub fn new(title: String, service: String, model: String) -> Self {
        Self {
            id: uid(),
            title,
            service,
            model,
            messages: Vec::new(),
            version: 0,
            updated_ms: now_ms(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub id: u64,
    pub title: String,
    pub service: String,
    pub model: String,
    pub updated_ms: u64,
    pub version: u64,
}

/// Lightweight handle containing only the SQLite path and canonical hashed
/// project key. Opens SQLite strictly per operation without holding locks.
#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
    project_key: String,
}

impl Store {
    pub fn for_project(root: &Path) -> Result<Self, String> {
        let db_path = path::default_db_path()?;
        Self::open(&db_path, root)
    }

    pub fn open(path: &Path, root: &Path) -> Result<Self, String> {
        let (canonical_root, project_key) = path::canonical_project_key(root)?;
        path::validate_and_prepare_db(path, root, &canonical_root)?;
        db::init_schema(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            project_key,
        })
    }

    pub fn list(&self) -> Result<Vec<Summary>, String> {
        path::verify_db_and_side_files(&self.path)?;
        db::list_threads(&self.path, &self.project_key)
    }

    pub fn get(&self, id: u64) -> Result<Option<Thread>, String> {
        path::verify_db_and_side_files(&self.path)?;
        db::get_thread(&self.path, &self.project_key, id)
    }

    pub fn save(&self, thread: &mut Thread) -> Result<(), String> {
        let prepared = validate::validate_thread(thread)?;
        path::verify_db_and_side_files(&self.path)?;
        let (next_version, next_updated_ms) =
            db::save_thread(&self.path, &self.project_key, thread, &prepared, now_ms())?;
        thread.version = next_version;
        thread.updated_ms = next_updated_ms;
        Ok(())
    }

    pub fn delete(&self, id: u64, version: u64) -> Result<(), String> {
        path::verify_db_and_side_files(&self.path)?;
        db::delete_thread(&self.path, &self.project_key, id, version)
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
