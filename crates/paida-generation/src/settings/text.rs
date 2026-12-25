//! Text model declarations. These are device-local capabilities, not consent to
//! upload files, run web searches or send unsolicited system instructions.
use super::{ModelSource, TextModel};
use crate::chat::{ChatProtocol, DiscoveredModel, ReasoningParams, resolve_reasoning};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TextField {
    Context,
    Output,
    Image,
    Video,
    Pdf,
    Structured,
    Search,
    System,
    Tools,
    Levels,
    Mapping,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TextAdvanced {
    pub smart: bool,
    pub manual: BTreeSet<TextField>,
    pub supports_video: bool,
    pub supports_pdf: bool,
    pub structured_output: bool,
    pub native_search: bool,
    pub mid_system_message: bool,
    pub reasoning_levels: Vec<String>,
    pub reasoning_mapping: String,
}

impl Default for TextAdvanced {
    fn default() -> Self {
        Self {
            smart: true,
            manual: BTreeSet::new(),
            supports_video: false,
            supports_pdf: false,
            structured_output: false,
            native_search: false,
            mid_system_message: false,
            reasoning_levels: Vec::new(),
            reasoning_mapping: String::new(),
        }
    }
}

impl TextAdvanced {
    pub fn follows(&self, field: TextField) -> bool {
        self.smart && !self.manual.contains(&field)
    }

    pub fn resolve(
        &self,
        protocol: ChatProtocol,
        level: Option<&str>,
    ) -> Result<Option<ReasoningParams>, String> {
        resolve_reasoning(
            protocol,
            &self.reasoning_levels,
            &self.reasoning_mapping,
            level,
        )
    }
}

/// Only match a known deployment and protocol. Do not infer features from
/// substrings such as "flash" or "vision" in arbitrary custom names.
pub fn text_recommendation(base_url: &str, protocol: ChatProtocol, id: &str) -> TextModel {
    let mut info = TextModel {
        protocol,
        ..TextModel::default()
    };
    let path_ok = url::Url::parse(base_url.trim()).is_ok_and(|url| {
        matches!(url.scheme(), "https" | "http")
            && url.has_host()
            && !url.path().trim_end_matches('/').ends_with("/messages")
    });
    if !path_ok
        || protocol != ChatProtocol::ChatCompletions
        || !matches!(
            id.trim().to_ascii_lowercase().as_str(),
            "deepseek-v4.1-flash" | "deepseek/deepseek-v4.1-flash"
        )
    {
        return info;
    }
    info.context_window = Some(1_000_000);
    info.max_output_tokens = Some(384_000);
    info.supports_vision = true;
    info.supports_tools = true;
    info.advanced = Some(TextAdvanced {
        reasoning_levels: ["low", "high", "max"].map(String::from).to_vec(),
        reasoning_mapping: r#"{"reasoning_effort": reasoningLevel}"#.into(),
        ..TextAdvanced::default()
    });
    info
}

impl TextModel {
    /// Older files had no smart flag. Keep their explicit values. A matching
    /// catalog entry may offer levels, but none is sent until one is chosen.
    pub fn effective_advanced(
        &self,
        source: ModelSource,
        base_url: &str,
        id: &str,
    ) -> TextAdvanced {
        let Some(mut options) = self.advanced.clone() else {
            if source == ModelSource::Catalog {
                return text_recommendation(base_url, self.protocol, id)
                    .advanced
                    .unwrap_or_default();
            }
            return TextAdvanced {
                smart: false,
                ..TextAdvanced::default()
            };
        };
        if options.follows(TextField::Mapping)
            && !options.reasoning_levels.is_empty()
            && (options.reasoning_mapping.is_empty()
                || options.reasoning_mapping == r#"{"reasoning_effort": reasoningLevel}"#)
        {
            // Keep automatic parameter names aligned with the active API
            // format if a provider changes its protocol after the model was saved.
            options.reasoning_mapping = text_recommendation(base_url, self.protocol, id)
                .advanced
                .map(|a| a.reasoning_mapping)
                .unwrap_or_default();
        }
        options
    }

    /// Merge only metadata this provider actually returned. A provider
    /// directory cannot install an expression, nor re-enable a user override.
    pub fn refresh_text_metadata(&mut self, model: &DiscoveredModel) {
        let preferences = self.advanced.clone().unwrap_or_default();
        if !preferences.smart {
            return;
        }
        let mut next = self.clone();
        if preferences.follows(TextField::Context)
            && let Some(limit) = model.context_window.filter(|&n| n > 0)
        {
            next.context_window = Some(limit);
        }
        if preferences.follows(TextField::Output)
            && let Some(output) = model
                .max_output_tokens
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&n| n > 0)
        {
            next.max_output_tokens = Some(output);
        }
        if preferences.follows(TextField::Image)
            && let Some(on) = model.supports_vision
        {
            next.supports_vision = on;
        }
        if preferences.follows(TextField::Tools)
            && let Some(on) = model.supports_tools
        {
            next.supports_tools = on;
        }
        if let (Some(ctx), Some(out)) = (next.context_window, next.max_output_tokens)
            && u64::from(out) > ctx
        {
            if preferences.follows(TextField::Output) {
                next.max_output_tokens = self.max_output_tokens.filter(|v| u64::from(*v) <= ctx);
            } else {
                next.context_window = self.context_window;
            }
        }
        if !model.hints.is_empty() {
            let hints = &model.hints;
            let advanced = next.advanced.get_or_insert_with(TextAdvanced::default);
            for (key, flag, dest) in [
                (TextField::Video, hints.video, &mut advanced.supports_video),
                (TextField::Pdf, hints.pdf, &mut advanced.supports_pdf),
                (
                    TextField::Structured,
                    hints.structured,
                    &mut advanced.structured_output,
                ),
                (TextField::Search, hints.search, &mut advanced.native_search),
                (
                    TextField::System,
                    hints.mid_system,
                    &mut advanced.mid_system_message,
                ),
            ] {
                if preferences.follows(key)
                    && let Some(on) = flag
                {
                    *dest = on;
                }
            }
            if preferences.follows(TextField::Levels)
                && let Some(levels) = &hints.levels
                && resolve_reasoning(self.protocol, levels, &advanced.reasoning_mapping, None)
                    .is_ok()
            {
                advanced.reasoning_levels = levels.clone();
            }
        }
        *self = next;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Capability, ModelEntry, ModelModality};
    use serde_json::json;

    #[test]
    fn legacy_manual_and_legacy_catalog_keep_their_wire_defaults() {
        let value = json!({"protocol":"chat_completions","supports_vision":true,"supports_tools":true,"context_window":1000000,"max_output_tokens":384000});
        let old: TextModel = serde_json::from_value(value.clone()).unwrap();
        let catalog = old.effective_advanced(
            ModelSource::Catalog,
            "https://gateway.example/v1",
            "deepseek-v4.1-flash",
        );
        assert!(catalog.smart && catalog.resolve(old.protocol, None).unwrap().is_none());
        assert_eq!(catalog.reasoning_levels, ["low", "high", "max"]);
        assert!(
            catalog
                .resolve(old.protocol, Some("high"))
                .unwrap()
                .is_some()
        );
        let manual = old.effective_advanced(
            ModelSource::Manual,
            "https://gateway.example/v1",
            "deepseek-v4.1-flash",
        );
        assert!(!manual.smart && manual.reasoning_levels.is_empty());
        assert_eq!(serde_json::to_value(old).unwrap(), value);
    }

    #[test]
    fn capabilities_are_declarations_not_media_generation_or_permission() {
        let mut entry = ModelEntry::new("chat".into(), ModelModality::Text);
        let advanced = TextAdvanced {
            supports_video: true,
            supports_pdf: true,
            native_search: true,
            mid_system_message: true,
            structured_output: true,
            ..TextAdvanced::default()
        };
        entry.text_model.as_mut().unwrap().advanced = Some(advanced);
        entry.validate().unwrap();
        assert_eq!(entry.capabilities, [Capability::Chat]);
        assert!(!entry.supports_image() && !entry.supports_video());
        let restored: ModelEntry =
            serde_json::from_str(&serde_json::to_string(&entry).unwrap()).unwrap();
        assert_eq!(restored, entry);
    }

    #[test]
    fn never_guess_unknown_or_mismatched_chat_protocol() {
        for (url, protocol, id) in [
            (
                "https://chat.example/v1",
                ChatProtocol::Responses,
                "deepseek-v4.1-flash",
            ),
            (
                "https://chat.example/v1/messages",
                ChatProtocol::ChatCompletions,
                "deepseek-v4.1-flash",
            ),
            ("", ChatProtocol::ChatCompletions, "deepseek-v4.1-flash"),
            (
                "https://chat.example/",
                ChatProtocol::ChatCompletions,
                "fake-deepseek-v4.1-flash",
            ),
        ] {
            let tm = text_recommendation(url, protocol, id);
            assert_eq!(
                tm,
                TextModel {
                    protocol,
                    ..Default::default()
                }
            );
        }
    }
}
