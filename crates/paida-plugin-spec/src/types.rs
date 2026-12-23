//! Public data types for Paida native provider v1 manifests, plans, quotes,
//! and parsed task states. None of these types contain credentials or JS source.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::collections::BTreeMap;

/// Static manifest extracted from `globalThis.paida` by a plugin runtime.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub api_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub models: Vec<Value>,
    pub hooks: Vec<String>,
    pub sha256: String,
}

impl Manifest {
    pub fn has_hook(&self, hook: &str) -> bool {
        self.hooks.iter().any(|h| h == hook)
    }

    pub fn missing_required_hooks(&self) -> Vec<&'static str> {
        crate::REQUIRED_HOOKS
            .iter()
            .copied()
            .filter(|name| !self.has_hook(name))
            .collect()
    }
}

/// Allowed HTTP verbs for provider request plans.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Post,
    Delete,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Delete => "DELETE",
        }
    }
}

/// Placeholders referenced inside a [`RequestPlan::body`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanPlaceholders {
    /// Sorted unique approved input image indices referenced via `{"$image": i}`.
    pub images: Vec<usize>,
    /// True if `{"$mask": true}` appears in the request body.
    pub mask: bool,
}

/// Validated relative HTTP request plan returned by `modelsRequest`, `submit`,
/// `poll`, or `cancel`. Paths are strictly relative to the operator base URL.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestPlan {
    pub path: String,
    pub method: HttpMethod,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub query: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
}

impl RequestPlan {
    /// Lists every `{$image: i}` and `{$mask: true}` placeholder inside `body`.
    pub fn placeholders(&self) -> PlanPlaceholders {
        let mut out = PlanPlaceholders::default();
        if let Some(body) = &self.body {
            let mut stack = vec![body];
            while let Some(node) = stack.pop() {
                match node {
                    Value::Object(map) => {
                        if map.len() == 1 {
                            if let Some(idx) = map.get("$image").and_then(Value::as_u64) {
                                if let Ok(i) = usize::try_from(idx) {
                                    out.images.push(i);
                                }
                                continue;
                            }
                            if map.get("$mask").and_then(Value::as_bool) == Some(true) {
                                out.mask = true;
                                continue;
                            }
                        }
                        for value in map.values() {
                            stack.push(value);
                        }
                    }
                    Value::Array(items) => {
                        for item in items {
                            stack.push(item);
                        }
                    }
                    _ => {}
                }
            }
        }
        out.images.sort_unstable();
        out.images.dedup();
        out
    }
}

/// Metadata-only cost estimate returned by `estimate`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub amount: f64,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Which phase produced the JSON payload passed to `parse`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParseKind {
    Submit,
    Poll,
}

impl ParseKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Submit => "submit",
            Self::Poll => "poll",
        }
    }
}

/// Terminal output produced by a succeeded generation task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskResult {
    Url(String),
    Base64(String),
}

/// Validated state returned by the `parse` hook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskState {
    Pending {
        task_id: String,
        progress: Option<u8>,
    },
    Succeeded(TaskResult),
    Failed,
}

impl Serialize for TaskState {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "state", rename_all = "snake_case")]
        enum Wire<'a> {
            Pending {
                #[serde(rename = "taskId")]
                task_id: &'a str,
                #[serde(skip_serializing_if = "Option::is_none")]
                progress: Option<u8>,
            },
            Succeeded {
                #[serde(skip_serializing_if = "Option::is_none")]
                url: Option<&'a str>,
                #[serde(skip_serializing_if = "Option::is_none")]
                base64: Option<&'a str>,
            },
            Failed,
        }
        let wire = match self {
            Self::Pending { task_id, progress } => Wire::Pending {
                task_id,
                progress: *progress,
            },
            Self::Succeeded(TaskResult::Url(url)) => Wire::Succeeded {
                url: Some(url),
                base64: None,
            },
            Self::Succeeded(TaskResult::Base64(base64)) => Wire::Succeeded {
                url: None,
                base64: Some(base64),
            },
            Self::Failed => Wire::Failed,
        };
        wire.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for TaskState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        crate::validate::parse_task_state(&value).map_err(serde::de::Error::custom)
    }
}
