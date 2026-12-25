//! Conservative discovery preview state for chat `/models`, media directories,
//! and plugin `parseModels` refreshes.
//!
//! Entries lacking explicit capabilities are never auto-enabled for generation;
//! operators inspect and opt in explicitly.
use crate::picker::PickerModality;
use paida_kit::chat::{ChatProtocol, DiscoveredModel};
use std::collections::BTreeSet;

/// Origin of the current discovery preview batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiscoverySource {
    #[default]
    MediaCatalog,
    ChatModels(ChatProtocol),
    PluginModels,
}

impl DiscoverySource {
    pub fn label(self) -> &'static str {
        match self {
            Self::MediaCatalog => "媒体目录",
            Self::ChatModels(ChatProtocol::ChatCompletions) => "Chat 目录",
            Self::ChatModels(ChatProtocol::Responses) => "Responses 目录",
            Self::ChatModels(ChatProtocol::AnthropicMessages) => "Messages 目录",
            Self::PluginModels => "插件模型目录",
        }
    }
}

/// Host-projected discovery row with zero secrets or raw script payloads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryEntry {
    pub id: String,
    pub label: String,
    pub modality: Option<PickerModality>,
    pub has_explicit_capabilities: bool,
    pub supports_vision: Option<bool>,
    pub supports_tools: Option<bool>,
    pub context_window: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub protocol: Option<ChatProtocol>,
    pub tags: Vec<String>,
    pub already_configured: bool,
    pub manual_override: bool,
    pub unlisted: bool,
    pub owned_by: Option<String>,
}

impl DirectoryEntry {
    /// Projects an operator-only `paida_kit::chat::DiscoveredModel` without
    /// auto-enabling any image, video, or audio generation capability.
    pub fn from_chat_model(
        model: DiscoveredModel,
        protocol: ChatProtocol,
        already_configured: bool,
        manual_override: bool,
    ) -> Self {
        let mut tags = Vec::new();
        if model.supports_vision == Some(true) {
            tags.push("视觉".into());
        }
        if model.supports_tools == Some(true) {
            tags.push("工具".into());
        }
        for (flag, name) in [
            (model.hints.pdf, "PDF"),
            (model.hints.video, "视频输入"),
            (model.hints.structured, "结构化输出"),
            (model.hints.search, "联网搜索"),
            (model.hints.mid_system, "对话中系统消息"),
        ] {
            if flag == Some(true) {
                tags.push(name.to_owned());
            }
        }
        if let Some(ctx) = model.context_window {
            tags.push(format_limit_tag("ctx", ctx));
        }
        if let Some(out) = model.max_output_tokens {
            tags.push(format_limit_tag("out", out));
        }
        Self {
            id: model.id,
            label: model.label,
            modality: Some(PickerModality::Text),
            has_explicit_capabilities: true,
            supports_vision: model.supports_vision,
            supports_tools: model.supports_tools,
            context_window: model.context_window,
            max_output_tokens: model.max_output_tokens,
            protocol: Some(protocol),
            tags,
            already_configured,
            manual_override,
            unlisted: false,
            owned_by: model.owned_by,
        }
    }

    pub fn display_name(&self) -> &str {
        if self.label.trim().is_empty() {
            &self.id
        } else {
            &self.label
        }
    }

    /// True when the row may be imported immediately without inventing capabilities.
    /// Entries with `modality == None` or missing capabilities require manual declaration.
    pub fn can_auto_import(&self) -> bool {
        self.modality.is_some() && self.has_explicit_capabilities && !self.manual_override
    }
}

fn format_limit_tag(prefix: &str, value: u64) -> String {
    if value >= 1_000_000 {
        format!("{prefix} {}M", value / 1_000_000)
    } else if value >= 1_000 {
        format!("{prefix} {}K", value / 1_000)
    } else {
        format!("{prefix} {value}")
    }
}

/// Interactive preview & selection state for discovered models.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectoryState {
    pub source: DiscoverySource,
    pub entries: Vec<DirectoryEntry>,
    pub selected: BTreeSet<String>,
    pub query: String,
    pub modality_filter: Option<PickerModality>,
    pub message: String,
    pub hint: Option<String>,
    pub is_error: bool,
}

impl DirectoryState {
    pub fn replace(
        &mut self,
        source: DiscoverySource,
        entries: Vec<DirectoryEntry>,
        message: String,
        hint: Option<String>,
    ) {
        self.source = source;
        self.entries = entries;
        self.selected.clear();
        self.message = message;
        self.hint = hint;
        self.is_error = false;
    }

    pub fn set_error(&mut self, source: DiscoverySource, message: String, hint: Option<String>) {
        self.source = source;
        self.message = message;
        self.hint = hint;
        self.is_error = true;
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.selected.clear();
        self.query.clear();
        self.modality_filter = None;
        self.message.clear();
        self.hint = None;
        self.is_error = false;
    }

    pub fn set_query(&mut self, query: String) {
        self.query = query;
    }

    pub fn toggle_selected(&mut self, id: &str) {
        if self.selected.contains(id) {
            self.selected.remove(id);
        } else if self
            .entries
            .iter()
            .any(|e| e.id == id && e.can_auto_import())
        {
            self.selected.insert(id.to_owned());
        }
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.contains(id)
    }

    pub fn select_all_eligible(&mut self) {
        let visible_ids: Vec<String> = self
            .filtered()
            .into_iter()
            .filter(|e| e.can_auto_import() && !e.already_configured)
            .map(|e| e.id.clone())
            .collect();
        for id in visible_ids {
            self.selected.insert(id);
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
    }

    pub fn selected_ids(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|e| self.selected.contains(&e.id))
            .map(|e| e.id.clone())
            .collect()
    }

    pub fn filtered(&self) -> Vec<&DirectoryEntry> {
        let q = self.query.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .filter(|e| self.modality_filter.is_none_or(|m| e.modality == Some(m)))
            .filter(|e| {
                q.is_empty()
                    || e.id.to_ascii_lowercase().contains(&q)
                    || e.label.to_ascii_lowercase().contains(&q)
                    || e.owned_by
                        .as_deref()
                        .is_some_and(|o| o.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }
}
