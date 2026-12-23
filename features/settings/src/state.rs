//! State definitions, chat onboarding presets, and safe plugin preview metadata.
use crate::validation::ValidationIssue;
use paida_kit::chat::ChatProtocol;

/// Operator auth modes mirrored from the Settings form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuthMode {
    None,
    #[default]
    Password,
    Environment,
    File,
}

/// Supported auth header presets plus custom `X-*` header support.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuthHeaderChoice {
    #[default]
    Authorization,
    XApiKey,
    ApiKey,
    Custom,
}

pub const AUTH_HEADER_PRESETS: &[(AuthHeaderChoice, &str, &str)] = &[
    (AuthHeaderChoice::Authorization, "Authorization", "Bearer"),
    (AuthHeaderChoice::XApiKey, "X-API-Key", "X-API-Key"),
    (AuthHeaderChoice::ApiKey, "api-key", "api-key"),
];

impl AuthHeaderChoice {
    pub fn from_header(header: &str) -> Self {
        let lower = header.trim().to_ascii_lowercase();
        match lower.as_str() {
            "" | "authorization" => Self::Authorization,
            "x-api-key" => Self::XApiKey,
            "api-key" => Self::ApiKey,
            _ => Self::Custom,
        }
    }

    pub const fn default_header(self) -> &'static str {
        match self {
            Self::Authorization => "Authorization",
            Self::XApiKey => "X-API-Key",
            Self::ApiKey => "api-key",
            Self::Custom => "X-API-Key",
        }
    }
}

/// Provider driver categories mirroring `paida_generation::Driver`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DriverChoice {
    #[default]
    Openai,
    Custom,
    Comfyui,
    Tela,
    Plugin,
}

impl DriverChoice {
    pub const ALL: [Self; 5] = [
        Self::Openai,
        Self::Custom,
        Self::Comfyui,
        Self::Tela,
        Self::Plugin,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Openai => "OpenAI 兼容 (/images & /videos & /chat)",
            Self::Custom => "自定义 HTTP 映射",
            Self::Comfyui => "ComfyUI API 工作流",
            Self::Tela => "Tela 服务",
            Self::Plugin => "脚本插件 (受限 JS)",
        }
    }
}

/// Static chat provider presets (no credentials, no network calls).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatPresetSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    pub auth_header: &'static str,
    pub protocol: ChatProtocol,
    pub note: &'static str,
}

pub const CHAT_PRESETS: &[ChatPresetSpec] = &[
    ChatPresetSpec {
        id: "openai-chat",
        name: "OpenAI 对话",
        base_url: "https://api.openai.com/v1",
        auth_header: "Authorization",
        protocol: ChatProtocol::Responses,
        note: "支持 Responses 与 Chat Completions 协议",
    },
    ChatPresetSpec {
        id: "anthropic-chat",
        name: "Anthropic 对话",
        base_url: "https://api.anthropic.com",
        auth_header: "x-api-key",
        protocol: ChatProtocol::AnthropicMessages,
        note: "默认 x-api-key 与 Anthropic Messages 协议",
    },
    ChatPresetSpec {
        id: "deepseek-chat",
        name: "DeepSeek 对话",
        base_url: "https://api.deepseek.com/v1",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "Chat Completions 兼容网关",
    },
    ChatPresetSpec {
        id: "gemini-chat",
        name: "Gemini 对话兼容",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "OpenAI 兼容路径前缀，可按需修改",
    },
    ChatPresetSpec {
        id: "openrouter-chat",
        name: "OpenRouter 对话",
        base_url: "https://openrouter.ai/api/v1",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "聚合网关，支持自定义模型发现",
    },
    ChatPresetSpec {
        id: "custom-chat",
        name: "自定义对话网关",
        base_url: "",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "支持自定义 host 前缀与协议选择",
    },
];

/// Non-secret metadata summary of an imported JS provider plugin.
/// Never carries raw JS source code or credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginPreview {
    pub profile_id: String,
    pub name: String,
    pub sha256: String,
    pub model_count: usize,
    pub previous_sha256: Option<String>,
    pub is_reimport: bool,
}

impl PluginPreview {
    pub fn short_fingerprint(&self) -> String {
        short_sha256(&self.sha256)
    }

    pub fn fingerprint_changed(&self) -> bool {
        self.previous_sha256
            .as_deref()
            .is_some_and(|prev| prev != self.sha256)
    }
}

pub fn short_sha256(digest: &str) -> String {
    let trimmed = digest.trim();
    if trimmed.len() <= 20 {
        trimmed.to_owned()
    } else {
        format!("{}…{}", &trimmed[..12], &trimmed[trimmed.len() - 8..])
    }
}

/// Active transient drawer or menu inside the single Settings card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransientOverlay {
    #[default]
    None,
    PresetMenu,
    DriverMenu,
    OverflowMenu,
    AddModel,
    EditModel(usize),
    Advanced,
    PluginPreview,
    DiscoveryPreview,
}

/// Tracks which operator-initiated background action is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingAction {
    Save,
    Remove,
    Test,
    Catalog,
    DiscoverChat,
    RefreshPluginModels,
}

/// Pure feature state for provider settings editing & validation.
#[derive(Clone, Debug, Default)]
pub struct SettingsFeatureState {
    pub overlay: TransientOverlay,
    pub discovery_protocol: Option<ChatProtocol>,
    pub auth_header_choice: AuthHeaderChoice,
    pub staged_plugin: Option<PluginPreview>,
    pub pending: Option<PendingAction>,
    pub issues: Vec<ValidationIssue>,
}

impl SettingsFeatureState {
    pub fn effective_discovery_protocol(&self) -> ChatProtocol {
        self.discovery_protocol
            .unwrap_or(ChatProtocol::ChatCompletions)
    }

    /// Closes the innermost transient overlay in consistent Escape order.
    pub fn close_transient(&mut self) -> bool {
        if self.overlay != TransientOverlay::None {
            self.overlay = TransientOverlay::None;
            return true;
        }
        if self.staged_plugin.is_some() {
            self.staged_plugin = None;
            return true;
        }
        false
    }
}
