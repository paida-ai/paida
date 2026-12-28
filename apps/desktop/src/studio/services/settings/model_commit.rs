//! Commit a single model and all associated workflows as one form edit.
use super::super::{Field, Form};
use paida_generation::{ModelSource, ProviderKind};
use rune::TextEdit;

impl Form {
    pub fn commit_model_modal(&mut self) -> Result<String, String> {
        if let Some(m) = self.model_modal.as_mut() {
            m.poll_language();
        }
        let (editing_idx, make_default, built) = {
            let modal = self.model_modal.as_ref().ok_or("未打开模型编辑弹窗")?;
            (modal.editing_index, modal.make_default, modal.build_entry())
        };
        let mut entry = match built {
            Ok(e) => e,
            Err(err) => {
                if let Some(m) = self.model_modal.as_mut() {
                    if let Some(editor) = m.active_tela_mut() {
                        editor.reveal_issue();
                    }
                    m.error = Some(err.clone());
                }
                return Err(err);
            }
        };
        if self
            .profile
            .models
            .iter()
            .enumerate()
            .any(|(i, m)| Some(i) != editing_idx && m.id == entry.id)
        {
            let err = format!("模型 \"{}\" 已存在，请直接编辑现有条目", entry.id);
            if let Some(m) = self.model_modal.as_mut() {
                m.error = Some(err.clone());
            }
            return Err(err);
        }
        if self.domain == ProviderKind::Text
            && let Some(tm) = entry.text_model.as_mut()
        {
            tm.protocol = self.profile.effective_chat_protocol();
        }
        let staged = self.stage_workflows(&mut entry).and_then(|workflows| {
            self.capture_media_defaults()?;
            super::tela::check_entry(self, &entry)?;
            Ok(workflows)
        });
        match staged {
            Ok(Some(workflows)) => self.profile.workflows = workflows,
            Ok(None) => {}
            Err(err) => {
                if let Some(m) = self.model_modal.as_mut() {
                    m.error = Some(err.clone());
                }
                return Err(err);
            }
        }
        let prev_id = if let Some(idx) = editing_idx
            && let Some(prev) = self.profile.models.get(idx).cloned()
        {
            entry.enabled = prev.enabled;
            entry.source = prev.source;
            if prev.id == entry.id {
                entry.unlisted = prev.unlisted;
                if self.domain == ProviderKind::Text
                    && entry.label.is_empty()
                    && prev.label.trim() == prev.id
                {
                    entry.label = prev.label;
                }
            } else if self.domain == ProviderKind::Text || entry.tela.is_some() {
                // A manually renamed ID is no longer the original catalog row.
                entry.source = ModelSource::Manual;
            }
            if prev.tela.is_some() && entry.tela.is_none() {
                // Declining an existing H3 mapping is an explicit manual choice.
                entry.source = ModelSource::Manual;
            }
            if prev.modality.is_picture() && entry.supports_image() && entry.tela.is_none() {
                entry.image_profiles = prev.image_profiles;
                entry.edit_profiles = prev.edit_profiles;
            }
            self.profile.models[idx] = entry.clone();
            Some(prev.id)
        } else {
            entry.enabled = true;
            entry.source = ModelSource::Manual;
            self.profile.models.push(entry.clone());
            None
        };
        if make_default {
            self.profile.model = entry.id.clone();
            self.fields[Field::Model as usize] = TextEdit::new(entry.id.clone());
        } else if let Some(old) = prev_id.as_deref()
            && self.profile.model.trim() == old
        {
            self.profile.model.clear();
            self.fields[Field::Model as usize] = TextEdit::new("");
        }
        self.profile.sync_capabilities_from_models();
        self.model_modal = None;
        Ok(entry.id)
    }
}
