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
            Self::Openai => "OpenAI 兼容",
            Self::Custom => "自定义 HTTP",
            Self::Comfyui => "ComfyUI 工作流",
            Self::Tela => "Tela 服务",
            Self::Plugin => "受限 JS 插件",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::Openai => "支持对话、图片、视频与语音兼容接口",
            Self::Custom => "自定义提交路径、轮询与 JSON 映射",
            Self::Comfyui => "导入 API 格式工作流 JSON 并绑定节点",
            Self::Tela => "连接外部 Tela 媒体服务",
            Self::Plugin => "QuickJS 沙箱纯数据脚本，无系统权限",
        }
    }
}

/// Concise truthful protocol chip label shared across settings & discovery.
pub const fn chat_protocol_short_label(protocol: ChatProtocol) -> &'static str {
    match protocol {
        ChatProtocol::ChatCompletions => "Chat",
        ChatProtocol::Responses => "Responses",
        ChatProtocol::AnthropicMessages => "Messages",
    }
}

/// Human-readable protocol tooltip explaining endpoint suffixes without doubling `/v1`.
pub const fn chat_protocol_hint(protocol: ChatProtocol) -> &'static str {
    match protocol {
        ChatProtocol::ChatCompletions => {
            "OpenAI Chat Completions · /chat/completions 与 /models（已有 /v1 不重复）"
        }
        ChatProtocol::Responses => "OpenAI Responses · /responses 与 /models（已有 /v1 不重复）",
        ChatProtocol::AnthropicMessages => {
            "Anthropic Messages · /v1/messages 与 /v1/models（已有 /v1 不重复）"
        }
    }
}

/// Static permission boundary summary for restricted QuickJS provider plugins.
pub const PLUGIN_SANDBOX_PERMISSIONS: &[&str] = &[
    "仅向所配 Base URL 发起相对路径请求",
    "无法读取密钥、环境变量或本机文件",
    "无定时器、动态求值或子进程权限",
];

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
        name: "OpenAI",
        base_url: "https://api.openai.com/v1",
        auth_header: "Authorization",
        protocol: ChatProtocol::Responses,
        note: "默认 Responses 协议，也可切换 Chat Completions（已有 /v1 不重复）",
    },
    ChatPresetSpec {
        id: "anthropic-chat",
        name: "Anthropic",
        base_url: "https://api.anthropic.com",
        auth_header: "x-api-key",
        protocol: ChatProtocol::AnthropicMessages,
        note: "默认 x-api-key 与 Messages 协议（已有 /v1 不重复）",
    },
    ChatPresetSpec {
        id: "deepseek-chat",
        name: "DeepSeek",
        base_url: "https://api.deepseek.com/v1",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "OpenAI Chat Completions 兼容接口（已有 /v1 不重复）",
    },
    ChatPresetSpec {
        id: "bigmodel-chat",
        name: "智谱 BigModel",
        base_url: "https://open.bigmodel.cn/api/paas/v4",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "智谱开放平台对话接口，也可切换自定义编码套餐端点",
    },
    ChatPresetSpec {
        id: "ark-chat",
        name: "火山方舟 Ark",
        base_url: "https://ark.cn-beijing.volces.com/api/v3",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "预填方舟 /api/v3 对话地址，填入推理接入点或模型 ID",
    },
    ChatPresetSpec {
        id: "openrouter-chat",
        name: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "聚合对话网关，支持拉取模型目录",
    },
    ChatPresetSpec {
        id: "gemini-chat",
        name: "Gemini 兼容",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "OpenAI 兼容对话路径前缀，可按需修改",
    },
    ChatPresetSpec {
        id: "ollama-chat",
        name: "本地 Ollama",
        base_url: "http://127.0.0.1:11434/v1",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "本机回环地址，连接本地 Ollama 或 LM Studio 对话接口",
    },
    ChatPresetSpec {
        id: "custom-chat",
        name: "自定义对话网关",
        base_url: "",
        auth_header: "Authorization",
        protocol: ChatProtocol::ChatCompletions,
        note: "支持自定义 host 前缀与 Chat / Responses / Messages 协议",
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

    pub const fn sandbox_permissions(&self) -> &'static [&'static str] {
        PLUGIN_SANDBOX_PERMISSIONS
    }

    pub const fn network_policy(&self) -> &'static str {
        "导入与预览不联网；仅在点击「刷新插件模型」或发起生成时由宿主请求"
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
