//! Drafts are isolated from the saved provider until the modal is confirmed.
use super::super::{Field, Form};
use super::state::ModelModalState;
use paida_feature_settings::{parse_opt_u32, parse_opt_u64};
use paida_generation::{
    ModelEntry, ModelModality, ModelSource, Profile, TextAdvanced, TextField, TextModel,
    chat::{DiscoveredModel, validate_levels},
    text_recommendation,
};
use rune::TextEdit;

pub(in crate::studio::services) struct TextDraft {
    pub settings: TextAdvanced,
    pub mapping: TextEdit,
    pub level_edit: TextEdit,
    pub level_slot: Option<usize>,
    pub help: Option<&'static str>,
    pub base_url: String,
    /// Catalog metadata is used only for the same directory entry.
    catalog: Option<(String, TextModel)>,
    matched: String,
    suggested_mapping: String,
    had_focus: bool,
}

impl TextDraft {
    pub fn new(profile: &Profile, model: Option<&ModelEntry>) -> Self {
        let source = model.map_or(ModelSource::Manual, |m| m.source);
        let id = model.map_or("", |m| m.id.as_str());
        let existing = model.and_then(|m| m.text_model.as_ref());
        let options = existing
            .map(|m| {
                let mut meta = m.clone();
                meta.protocol = profile.effective_chat_protocol();
                meta.effective_advanced(source, &profile.base_url, id)
            })
            .unwrap_or_default();
        let catalog = existing
            .filter(|_| options.smart || source == ModelSource::Catalog)
            .map(|tm| (id.to_owned(), tm.clone()));
        Self {
            mapping: TextEdit::new(&options.reasoning_mapping).with_return_inserts_newline(true),
            suggested_mapping: options.reasoning_mapping.clone(),
            settings: options,
            level_edit: TextEdit::new(""),
            level_slot: None,
            help: None,
            base_url: profile.base_url.clone(),
            catalog,
            matched: id.to_owned(),
            had_focus: false,
        }
    }

    pub fn stop_level_edit(&mut self) {
        self.level_edit = TextEdit::new("");
        self.level_slot = None;
        self.had_focus = false;
    }

    fn levels_with_draft(&self) -> Result<Vec<String>, String> {
        let mut levels = self.settings.reasoning_levels.clone();
        let name = self.level_edit.text.trim();
        if let Some(index) = self.level_slot
            && !name.is_empty()
        {
            if let Some(current) = levels.get_mut(index) {
                *current = name.to_owned();
            } else {
                levels.push(name.to_owned());
            }
        }
        validate_levels(&levels)?;
        Ok(levels)
    }

    fn mapping_edited(&self) -> bool {
        self.settings.manual.contains(&TextField::Mapping)
            || self.mapping.text.trim() != self.suggested_mapping.trim()
    }

    fn commit_levels(&mut self, levels: Vec<String>) {
        if levels != self.settings.reasoning_levels {
            self.settings.manual.insert(TextField::Levels);
            self.settings.reasoning_levels = levels;
            if self.settings.reasoning_levels.is_empty() && !self.mapping_edited() {
                self.set_mapping("");
            }
        }
        self.stop_level_edit();
    }

    fn set_mapping(&mut self, value: &str) {
        self.suggested_mapping = value.to_owned();
        self.mapping = TextEdit::new(value).with_return_inserts_newline(true);
    }
}

fn merge_flags(target: &mut TextAdvanced, values: &TextAdvanced, policy: &TextAdvanced) {
    for (field, dest, value) in [
        (
            TextField::Video,
            &mut target.supports_video,
            values.supports_video,
        ),
        (
            TextField::Pdf,
            &mut target.supports_pdf,
            values.supports_pdf,
        ),
        (
            TextField::Structured,
            &mut target.structured_output,
            values.structured_output,
        ),
        (
            TextField::Search,
            &mut target.native_search,
            values.native_search,
        ),
        (
            TextField::System,
            &mut target.mid_system_message,
            values.mid_system_message,
        ),
    ] {
        if policy.follows(field) {
            *dest = value;
        }
    }
}

impl ModelModalState {
    pub fn begin_level(&mut self, slot: usize) {
        let name = self
            .language
            .settings
            .reasoning_levels
            .get(slot)
            .cloned()
            .unwrap_or_default();
        self.language.level_slot = Some(slot);
        self.language.level_edit = TextEdit::new(name);
        self.language.had_focus = false;
        self.error = None;
    }

    pub fn apply_level(&mut self) -> bool {
        match self.language.levels_with_draft() {
            Ok(levels) => {
                self.language.commit_levels(levels);
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }

    pub fn delete_level(&mut self, index: usize) {
        let mut levels = self.language.settings.reasoning_levels.clone();
        if index < levels.len() {
            levels.remove(index);
            self.language.commit_levels(levels);
            self.error = None;
        }
    }

    pub fn suggestions(&self) -> TextModel {
        let id = self.id_edit.text.trim();
        let mut candidate = text_recommendation(&self.language.base_url, self.protocol, id);
        if !self.language.settings.smart {
            return TextModel {
                protocol: self.protocol,
                ..TextModel::default()
            };
        }
        if let Some((original, saved)) = &self.language.catalog
            && original == id
        {
            let old = saved.advanced.as_ref();
            if old.is_none_or(|a| a.follows(TextField::Context)) {
                candidate.context_window = saved.context_window.or(candidate.context_window);
            }
            if old.is_none_or(|a| a.follows(TextField::Output)) {
                candidate.max_output_tokens =
                    saved.max_output_tokens.or(candidate.max_output_tokens);
            }
            if old.is_none_or(|a| a.follows(TextField::Image)) {
                candidate.supports_vision = saved.supports_vision;
            }
            if old.is_none_or(|a| a.follows(TextField::Tools)) {
                candidate.supports_tools = saved.supports_tools;
            }
            if let Some(original) = old {
                // A reset returns to the last known directory values, excluding
                // properties the user had overridden in the saved model.
                let extra = candidate.advanced.get_or_insert_with(TextAdvanced::default);
                merge_flags(extra, original, original);
                if original.follows(TextField::Levels) {
                    extra
                        .reasoning_levels
                        .clone_from(&original.reasoning_levels);
                }
                if original.follows(TextField::Mapping) && !original.reasoning_mapping.is_empty() {
                    extra
                        .reasoning_mapping
                        .clone_from(&original.reasoning_mapping);
                }
            }
        }
        candidate
    }

    pub fn suggested_limits(&self) -> (Option<u64>, Option<u32>) {
        let recommendation = self.suggestions();
        let current = self
            .context_window_edit
            .text
            .trim()
            .parse::<u64>()
            .ok()
            .or(recommendation.context_window);
        let output = recommendation
            .max_output_tokens
            .map(|max| current.map_or(max, |n| n.min(u64::from(max)) as u32));
        (recommendation.context_window, output)
    }

    pub fn load_smart_hints(&mut self) {
        if self.modality != ModelModality::Text || !self.language.settings.smart {
            return;
        }
        if self.language.settings.follows(TextField::Context) {
            self.context_window_edit = TextEdit::new("");
        }
        if self.language.settings.follows(TextField::Output) {
            self.max_output_edit = TextEdit::new("");
        }
    }

    fn refresh_suggestions(&mut self) {
        let hints = self.suggestions();
        let extra = hints.advanced.unwrap_or_default();
        let draft = &mut self.language;
        // A form may already have explicit switches when a pasted identifier
        // reaches validation before the next render tick.
        if draft.matched.is_empty() {
            if self.supports_vision {
                draft.settings.manual.insert(TextField::Image);
            }
            if self.supports_tools {
                draft.settings.manual.insert(TextField::Tools);
            }
        }
        draft.matched = self.id_edit.text.trim().to_owned();
        if draft.settings.follows(TextField::Image) {
            self.supports_vision = hints.supports_vision;
        }
        if draft.settings.follows(TextField::Tools) {
            self.supports_tools = hints.supports_tools;
        }
        let policy = draft.settings.clone();
        merge_flags(&mut draft.settings, &extra, &policy);
        if draft.settings.follows(TextField::Levels) {
            draft.settings.reasoning_levels = extra.reasoning_levels;
            draft.stop_level_edit();
        }
        if !draft.mapping_edited() && draft.settings.smart {
            draft.set_mapping(if draft.settings.reasoning_levels.is_empty() {
                ""
            } else {
                &extra.reasoning_mapping
            });
        }
    }

    pub fn reset_language(&mut self) {
        self.language.settings = TextAdvanced::default();
        self.language.stop_level_edit();
        self.language.help = None;
        self.language.set_mapping("");
        self.refresh_suggestions();
    }

    pub fn toggle_smart(&mut self) {
        self.error = None;
        if self.language.settings.smart {
            let (ctx, out) = self.suggested_limits();
            if self.context_window_edit.text.trim().is_empty() {
                self.context_window_edit =
                    TextEdit::new(ctx.map(|n| n.to_string()).unwrap_or_default());
            } else {
                self.language.settings.manual.insert(TextField::Context);
            }
            if self.max_output_edit.text.trim().is_empty() {
                self.max_output_edit =
                    TextEdit::new(out.map(|n| n.to_string()).unwrap_or_default());
            } else {
                self.language.settings.manual.insert(TextField::Output);
            }
            self.language.settings.smart = false;
        } else {
            self.language.settings.smart = true;
            let (ctx, out) = self.suggested_limits();
            for (field, edit, hint) in [
                (TextField::Context, &mut self.context_window_edit, ctx),
                (
                    TextField::Output,
                    &mut self.max_output_edit,
                    out.map(u64::from),
                ),
            ] {
                if edit.text.trim().parse::<u64>().ok() == hint {
                    self.language.settings.manual.remove(&field);
                    *edit = TextEdit::new("");
                } else if !edit.text.trim().is_empty() {
                    self.language.settings.manual.insert(field);
                }
            }
            self.refresh_suggestions();
        }
    }

    pub fn poll_language(&mut self) -> bool {
        if self.modality != ModelModality::Text {
            return false;
        }
        if self.language.level_slot.is_some() {
            let focused = self.language.level_edit.focused;
            let blur = self.language.had_focus && !focused;
            self.language.had_focus = focused;
            if blur {
                self.apply_level();
                return true;
            }
        }
        if self.language.matched != self.id_edit.text.trim() && !self.id_edit.is_composing() {
            if self.language.settings.smart {
                self.refresh_suggestions();
            } else {
                self.language.matched = self.id_edit.text.trim().to_owned();
            }
            self.error = None;
            return true;
        }
        false
    }

    pub fn toggle_text_field(&mut self, field: TextField) {
        let options = &mut self.language.settings;
        let flag = match field {
            TextField::Image => &mut self.supports_vision,
            TextField::Tools => &mut self.supports_tools,
            TextField::Pdf => &mut options.supports_pdf,
            TextField::Video => &mut options.supports_video,
            TextField::System => &mut options.mid_system_message,
            TextField::Structured => &mut options.structured_output,
            TextField::Search => &mut options.native_search,
            _ => return,
        };
        *flag = !*flag;
        options.manual.insert(field);
    }

    pub fn build_text(&self) -> Result<TextModel, String> {
        let (ctx_hint, out_hint) = self.suggested_limits();
        let ctx = parse_opt_u64(&self.context_window_edit.text, "上下文窗口")?;
        let out = parse_opt_u32(&self.max_output_edit.text, "最大输出 Token")?;
        let mut extra = self.language.settings.clone();
        let levels = self.language.levels_with_draft()?;
        if levels != extra.reasoning_levels {
            extra.manual.insert(TextField::Levels);
        }
        extra.reasoning_levels = levels;
        if self.language.mapping_edited() {
            extra.manual.insert(TextField::Mapping);
        }
        extra.reasoning_mapping = self.language.mapping.text.trim().to_owned();
        for (field, is_set) in [
            (TextField::Context, ctx.is_some()),
            (TextField::Output, out.is_some()),
        ] {
            if is_set {
                extra.manual.insert(field);
            } else {
                extra.manual.remove(&field);
            }
        }
        let model = TextModel {
            protocol: self.protocol,
            supports_vision: self.supports_vision,
            supports_tools: self.supports_tools,
            context_window: ctx.or(ctx_hint),
            max_output_tokens: out.or(out_hint),
            advanced: Some(extra),
        };
        model.validate()?;
        Ok(model)
    }
}

impl Form {
    pub fn refresh_text_directory(&mut self, entries: &[DiscoveredModel]) -> bool {
        let mut changed = false;
        for item in &mut self.profile.models {
            let Some(meta) = item.text_model.as_mut() else {
                continue;
            };
            if !meta
                .advanced
                .as_ref()
                .map_or(item.source == ModelSource::Catalog, |a| a.smart)
            {
                continue;
            }
            let Some(row) = entries.iter().find(|m| m.id == item.id) else {
                continue;
            };
            let original = meta.clone();
            if meta.advanced.is_none() && !row.hints.is_empty() {
                meta.advanced =
                    Some(meta.effective_advanced(item.source, &self.profile.base_url, &item.id));
            }
            meta.refresh_text_metadata(row);
            changed |= *meta != original;
        }
        changed
    }

    pub fn set_dialog_endpoint(&mut self) {
        let base = self.value(Field::Address).trim().to_owned();
        if let Some(modal) = self.model_modal.as_mut() {
            modal.language.base_url = base;
        }
    }
}
