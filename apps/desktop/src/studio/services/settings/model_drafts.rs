//! Per-model drawer draft lifecycle, snapshot/restore, validation, modality
//! resets, and video profile combination row management for provider Settings.
use super::super::form::{Field, Form};
use paida_feature_settings::{
    ModalityChoice, ModelDraft, VideoProfileDraft, format_csv_strings, format_csv_u32,
    parse_csv_durations, parse_csv_strings, parse_csv_voices, parse_opt_u32, parse_opt_u64,
    parse_opt_usize, validate_new_model_input,
};
use paida_generation::{
    AudioControl, Capability, ModelEntry, ModelModality, ModelSource, TextModel, VideoProfile,
    chat::ChatProtocol,
};
use rune::TextEdit;

fn text(value: impl Into<String>) -> TextEdit {
    TextEdit::new(value.into())
}

impl Form {
    pub fn has_model_draft(&self, id: &str) -> bool {
        self.model_drafts.contains_key(id)
    }

    pub fn open_add_model_drawer(&mut self) {
        self.adding_model = !self.adding_model;
        self.drawer_error = None;
        if self.adding_model {
            self.close_model_drawer_keep_draft();
        }
    }

    pub fn try_add_new_model(&mut self) -> std::result::Result<(), String> {
        let existing_ids: Vec<&str> = self.profile.models.iter().map(|m| m.id.as_str()).collect();
        let (id, lbl) = validate_new_model_input(
            &self.fields[Field::NewModel as usize].text,
            &self.fields[Field::NewModelLabel as usize].text,
            &existing_ids,
        )?;
        self.add_model_with(id, lbl, self.new_model_modality, ModelSource::Manual);
        self.fields[Field::NewModel as usize] = text("");
        self.fields[Field::NewModelLabel as usize] = text("");
        self.drawer_error = None;
        self.adding_model = false;
        Ok(())
    }

    fn capture_model_draft(&self, m: &ModelEntry) -> ModelDraft {
        use Field::*;
        let modality = match m.modality {
            ModelModality::Text => ModalityChoice::Text,
            ModelModality::Audio => ModalityChoice::Audio,
            ModelModality::Image => ModalityChoice::Image,
            ModelModality::Video => ModalityChoice::Video,
        };
        let tm = m.text_model.as_ref();
        ModelDraft {
            id: m.id.clone(),
            label: self.fields[ModelLabel as usize].text.clone(),
            modality,
            protocol: tm.map_or(ChatProtocol::ChatCompletions, |t| t.protocol),
            supports_vision: tm.is_some_and(|t| t.supports_vision),
            supports_tools: tm.is_some_and(|t| t.supports_tools),
            context_window: self.fields[ModelContextWindow as usize].text.clone(),
            max_output_tokens: self.fields[ModelMaxOutput as usize].text.clone(),
            voices: self.fields[ModelVoices as usize].text.clone(),
            durations: self.fields[ModelDurations as usize].text.clone(),
            aspect_ratios: self.fields[ModelAspectRatios as usize].text.clone(),
            resolutions: self.fields[ModelResolutions as usize].text.clone(),
            max_input_images: self.fields[ModelMaxImages as usize].text.clone(),
            max_input_videos: self.fields[ModelMaxVideos as usize].text.clone(),
            new_video_profile: VideoProfileDraft {
                seconds: self.fields[VideoProfSeconds as usize].text.clone(),
                resolution: self.fields[VideoProfResolution as usize].text.clone(),
                aspect_ratios: self.fields[VideoProfRatios as usize].text.clone(),
            },
        }
    }

    fn apply_model_draft_fields(&mut self, d: &ModelDraft) {
        use Field::*;
        self.fields[ModelLabel as usize] = text(d.label.clone());
        self.fields[ModelContextWindow as usize] = text(d.context_window.clone());
        self.fields[ModelMaxOutput as usize] = text(d.max_output_tokens.clone());
        self.fields[ModelVoices as usize] = text(d.voices.clone());
        self.fields[ModelDurations as usize] = text(d.durations.clone());
        self.fields[ModelAspectRatios as usize] = text(d.aspect_ratios.clone());
        self.fields[ModelResolutions as usize] = text(d.resolutions.clone());
        self.fields[ModelMaxImages as usize] = text(d.max_input_images.clone());
        self.fields[ModelMaxVideos as usize] = text(d.max_input_videos.clone());
        self.fields[VideoProfSeconds as usize] = text(d.new_video_profile.seconds.clone());
        self.fields[VideoProfResolution as usize] = text(d.new_video_profile.resolution.clone());
        self.fields[VideoProfRatios as usize] = text(d.new_video_profile.aspect_ratios.clone());
    }

    pub fn close_model_drawer_keep_draft(&mut self) {
        let Some(idx) = self.editing_model.take() else {
            return;
        };
        if let Some(current) = self.profile.models.get(idx).cloned() {
            let draft = self.capture_model_draft(&current);
            self.model_drafts
                .insert(current.id.clone(), (current, draft));
        }
        if let Some((b_idx, orig)) = self.model_drawer_backup.take()
            && b_idx == idx
            && idx < self.profile.models.len()
        {
            self.profile.models[idx] = orig;
            self.profile.sync_capabilities_from_models();
        }
        self.drawer_error = None;
    }

    pub fn apply_model_drawer(&mut self, idx: usize) -> std::result::Result<(), String> {
        if let Err(err) = self.commit_model_draft(idx) {
            self.drawer_error = Some(err.clone());
            return Err(err);
        }
        if let Some(id) = self.profile.models.get(idx).map(|m| m.id.clone()) {
            self.model_drafts.remove(&id);
        }
        self.model_drawer_backup = None;
        self.drawer_error = None;
        self.editing_model = None;
        Ok(())
    }

    pub fn cancel_model_drawer(&mut self, idx: usize) {
        if let Some(id) = self.profile.models.get(idx).map(|m| m.id.clone()) {
            self.model_drafts.remove(&id);
        }
        if let Some((b_idx, orig)) = self.model_drawer_backup.take()
            && b_idx == idx
            && idx < self.profile.models.len()
        {
            self.profile.models[idx] = orig;
            self.profile.sync_capabilities_from_models();
        }
        self.drawer_error = None;
        self.editing_model = None;
    }

    pub fn open_model_drawer(&mut self, idx: usize) {
        if self.editing_model == Some(idx) {
            self.close_model_drawer_keep_draft();
            return;
        }
        self.adding_model = false;
        self.close_model_drawer_keep_draft();
        if let Some(orig) = self.profile.models.get(idx).cloned() {
            self.model_drawer_backup = Some((idx, orig.clone()));
            self.editing_model = Some(idx);
            self.drawer_error = None;
            if let Some((draft_entry, draft_fields)) = self.model_drafts.get(&orig.id).cloned() {
                self.profile.models[idx] = draft_entry;
                self.apply_model_draft_fields(&draft_fields);
            } else {
                self.load_model_draft(idx);
            }
        }
    }

    pub fn load_model_draft(&mut self, idx: usize) {
        use Field::*;
        let Some(m) = self.profile.models.get(idx) else {
            return;
        };
        self.fields[ModelLabel as usize] = text(m.label.clone());
        let tm = m.text_model.as_ref();
        self.fields[ModelContextWindow as usize] = text(
            tm.and_then(|t| t.context_window)
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        self.fields[ModelMaxOutput as usize] = text(
            tm.and_then(|t| t.max_output_tokens)
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        self.fields[ModelVoices as usize] = text(format_csv_strings(&m.voices));
        self.fields[ModelDurations as usize] = text(format_csv_u32(&m.durations));
        self.fields[ModelAspectRatios as usize] = text(format_csv_strings(&m.aspect_ratios));
        self.fields[ModelResolutions as usize] = text(format_csv_strings(&m.resolutions));
        self.fields[ModelMaxImages as usize] = text(
            m.max_input_images
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        self.fields[ModelMaxVideos as usize] = text(
            m.max_input_videos
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        self.fields[VideoProfSeconds as usize] = text("");
        self.fields[VideoProfResolution as usize] = text("");
        self.fields[VideoProfRatios as usize] = text("");
    }

    pub fn commit_model_draft(&mut self, idx: usize) -> std::result::Result<(), String> {
        use Field::*;
        let Some(m) = self.profile.models.get_mut(idx) else {
            return Ok(());
        };
        let label = self.fields[ModelLabel as usize].text.trim();
        if label.chars().count() > 80 {
            return Err("模型显示名称不能超过 80 个字符".into());
        }
        m.label = label.to_owned();
        match m.modality {
            ModelModality::Text => {
                let ctx =
                    parse_opt_u64(&self.fields[ModelContextWindow as usize].text, "上下文窗口")?;
                let max_out =
                    parse_opt_u32(&self.fields[ModelMaxOutput as usize].text, "最大输出 token")?;
                let tm = m.text_model.get_or_insert_with(TextModel::default);
                tm.context_window = ctx;
                tm.max_output_tokens = max_out;
                tm.validate()?;
            }
            ModelModality::Audio => {
                m.voices = parse_csv_voices(&self.fields[ModelVoices as usize].text)?;
                let allows_dur = m
                    .capabilities
                    .iter()
                    .any(|c| matches!(c, Capability::Music | Capability::SoundEffect));
                m.durations = if allows_dur {
                    parse_csv_durations(&self.fields[ModelDurations as usize].text)?
                } else {
                    vec![]
                };
            }
            ModelModality::Image => {
                m.aspect_ratios =
                    parse_csv_strings(&self.fields[ModelAspectRatios as usize].text, 32, 32)?;
                m.resolutions =
                    parse_csv_strings(&self.fields[ModelResolutions as usize].text, 64, 32)?;
                m.max_input_images =
                    parse_opt_usize(&self.fields[ModelMaxImages as usize].text, "参考图上限", 16)?;
            }
            ModelModality::Video => {
                m.aspect_ratios =
                    parse_csv_strings(&self.fields[ModelAspectRatios as usize].text, 32, 32)?;
                m.resolutions =
                    parse_csv_strings(&self.fields[ModelResolutions as usize].text, 64, 32)?;
                m.durations = parse_csv_durations(&self.fields[ModelDurations as usize].text)?;
                m.max_input_images =
                    parse_opt_usize(&self.fields[ModelMaxImages as usize].text, "参考图上限", 16)?;
                m.max_input_videos = parse_opt_usize(
                    &self.fields[ModelMaxVideos as usize].text,
                    "参考视频上限",
                    8,
                )?;
            }
        }
        m.validate()?;
        self.profile.sync_capabilities_from_models();
        Ok(())
    }

    pub fn set_model_modality(&mut self, idx: usize, modality: ModelModality) {
        let Some(m) = self.profile.models.get_mut(idx) else {
            return;
        };
        if m.modality == modality {
            return;
        }
        m.modality = modality;
        m.capabilities = match modality {
            ModelModality::Text => vec![Capability::Chat],
            ModelModality::Audio => vec![Capability::Speech],
            ModelModality::Image => vec![Capability::Image],
            ModelModality::Video => vec![Capability::Video],
        };
        match modality {
            ModelModality::Text => {
                m.text_model = Some(TextModel::default());
                m.audio_control = AudioControl::Unknown;
                m.aspect_ratios.clear();
                m.resolutions.clear();
                m.durations.clear();
                m.voices.clear();
                m.video_profiles.clear();
                m.image_profiles.clear();
                m.edit_profiles.clear();
                m.max_input_images = None;
                m.max_input_videos = None;
            }
            ModelModality::Audio => {
                m.text_model = None;
                m.audio_control = AudioControl::Unknown;
                m.aspect_ratios.clear();
                m.resolutions.clear();
                m.durations.clear();
                m.video_profiles.clear();
                m.image_profiles.clear();
                m.edit_profiles.clear();
                m.max_input_images = None;
                m.max_input_videos = None;
            }
            ModelModality::Image => {
                m.text_model = None;
                m.audio_control = AudioControl::Unknown;
                m.voices.clear();
                m.video_profiles.clear();
                m.durations.clear();
                m.max_input_videos = None;
            }
            ModelModality::Video => {
                m.text_model = None;
                m.voices.clear();
                m.image_profiles.clear();
                m.edit_profiles.clear();
            }
        }
        self.profile.sync_capabilities_from_models();
        self.load_model_draft(idx);
    }

    pub fn add_video_profile_row(&mut self, idx: usize) -> std::result::Result<(), String> {
        let draft = VideoProfileDraft {
            seconds: self.fields[Field::VideoProfSeconds as usize].text.clone(),
            resolution: self.fields[Field::VideoProfResolution as usize]
                .text
                .clone(),
            aspect_ratios: self.fields[Field::VideoProfRatios as usize].text.clone(),
        };
        let (seconds, resolution, aspect_ratios) = draft.parse()?;
        let vp = VideoProfile {
            seconds,
            resolution,
            aspect_ratios,
        };
        vp.validate()?;
        let Some(m) = self.profile.models.get_mut(idx) else {
            return Ok(());
        };
        if let Some(existing) = m
            .video_profiles
            .iter_mut()
            .find(|row| row.seconds == vp.seconds && row.resolution == vp.resolution)
        {
            existing.aspect_ratios = vp.aspect_ratios;
        } else {
            m.video_profiles.push(vp);
        }
        self.fields[Field::VideoProfSeconds as usize] = text("");
        self.fields[Field::VideoProfResolution as usize] = text("");
        self.fields[Field::VideoProfRatios as usize] = text("");
        Ok(())
    }
}
