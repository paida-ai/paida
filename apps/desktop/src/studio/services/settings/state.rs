//! Modal states, autosave orchestration, template selection, validation error
//! mapping, fingerprinting, and model-level connectivity probes for Model Settings.
use super::super::{Auth, Field, Form, discovery};
pub(in crate::studio::services) use super::fingerprint::{
    WATCHED_BLUR_FIELDS, form_fingerprint, map_validation_error,
};
use paida_feature_settings::{
    VideoProfileDraft, format_csv_strings, format_csv_u32, parse_csv_durations, parse_csv_strings,
    parse_csv_voices, parse_opt_usize,
};
use paida_generation::{
    AudioControl, Capability, CatalogModel, Credential, CredentialStatus, ModelEntry,
    ModelModality, ModelSource, Profile, ProviderKind, TextModel, VideoProfile, chat::ChatProtocol,
};
use rune::{SecretString, TextEdit};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio::services) enum TemplateChoice {
    ChatPreset(&'static str),
    MediaPreset(&'static str),
    Blank(ProviderKind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::studio::services) struct CatalogRow {
    pub id: String,
    pub display_name: String,
    pub already_added: bool,
    pub discovered_entry: Option<ModelEntry>,
    pub text_meta: Option<TextModel>,
}

pub(in crate::studio::services) struct CatalogModalState {
    pub query: TextEdit,
    pub entries: Vec<CatalogRow>,
    pub selected: BTreeSet<String>,
}

impl CatalogModalState {
    pub fn from_catalog(existing: &[ModelEntry], models: Vec<CatalogModel>) -> Self {
        let entries = models
            .into_iter()
            .map(|m| {
                let already_added = existing.iter().any(|e| e.id == m.id);
                let display_name = m
                    .display_name
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        m.discovered
                            .as_ref()
                            .map(|d| d.label.trim().to_owned())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or_else(|| m.id.clone());
                CatalogRow {
                    id: m.id,
                    display_name,
                    already_added,
                    discovered_entry: m.discovered,
                    text_meta: None,
                }
            })
            .collect();
        Self {
            query: TextEdit::new(""),
            entries,
            selected: BTreeSet::new(),
        }
    }

    pub fn from_chat_models(
        profile: &Profile,
        protocol: ChatProtocol,
        models: Vec<paida_generation::chat::DiscoveredModel>,
    ) -> Self {
        let entries = models
            .into_iter()
            .map(|m| {
                let already_added = profile.models.iter().any(|e| e.id == m.id);
                let mut metadata =
                    paida_generation::text_recommendation(&profile.base_url, protocol, &m.id);
                metadata.refresh_text_metadata(&m);
                let display_name = if m.label.trim().is_empty() {
                    m.id.clone()
                } else {
                    m.label.trim().to_owned()
                };
                CatalogRow {
                    id: m.id,
                    display_name,
                    already_added,
                    discovered_entry: None,
                    text_meta: Some(metadata),
                }
            })
            .collect();
        Self {
            query: TextEdit::new(""),
            entries,
            selected: BTreeSet::new(),
        }
    }

    pub fn from_plugin_models(existing: &[ModelEntry], models: Vec<ModelEntry>) -> Self {
        let entries = models
            .into_iter()
            .filter(|m| m.modality != ModelModality::Text)
            .map(|m| {
                let already_added = existing.iter().any(|e| e.id == m.id);
                let display_name = m.display_name().to_owned();
                let id = m.id.clone();
                CatalogRow {
                    id,
                    display_name,
                    already_added,
                    discovered_entry: Some(m),
                    text_meta: None,
                }
            })
            .collect();
        Self {
            query: TextEdit::new(""),
            entries,
            selected: BTreeSet::new(),
        }
    }

    pub fn filtered(&self) -> Vec<&CatalogRow> {
        let q = self.query.text.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.entries.iter().collect();
        }
        self.entries
            .iter()
            .filter(|row| {
                row.id.to_ascii_lowercase().contains(&q)
                    || row.display_name.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn toggle(&mut self, id: &str) {
        let Some(row) = self.entries.iter().find(|r| r.id == id) else {
            return;
        };
        if row.already_added {
            return;
        }
        if !self.selected.remove(id) {
            self.selected.insert(id.to_owned());
        }
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }
}

pub(in crate::studio::services) struct ModelModalState {
    pub domain: ProviderKind,
    pub editing_index: Option<usize>,
    pub id_edit: TextEdit,
    pub label_edit: TextEdit,
    pub modality: ModelModality,
    pub capabilities: Vec<Capability>,
    pub protocol: ChatProtocol,
    pub language: super::text_state::TextDraft,
    pub supports_vision: bool,
    pub supports_tools: bool,
    pub context_window_edit: TextEdit,
    pub max_output_edit: TextEdit,
    pub voices_edit: TextEdit,
    pub durations_edit: TextEdit,
    pub aspect_ratios_edit: TextEdit,
    pub resolutions_edit: TextEdit,
    pub max_images_edit: TextEdit,
    pub max_videos_edit: TextEdit,
    pub audio_control: AudioControl,
    pub video_profiles: Vec<VideoProfile>,
    pub vp_seconds_edit: TextEdit,
    pub vp_resolution_edit: TextEdit,
    pub vp_ratios_edit: TextEdit,
    pub make_default: bool,
    pub show_advanced: bool,
    pub error: Option<String>,
}

pub(in crate::studio::services) fn allowed_caps(modality: ModelModality) -> &'static [Capability] {
    match modality {
        ModelModality::Text => &[Capability::Chat],
        ModelModality::Audio => &[
            Capability::Speech,
            Capability::Music,
            Capability::SoundEffect,
        ],
        ModelModality::Image => &[
            Capability::Image,
            Capability::Edit,
            Capability::Inpaint,
            Capability::Panorama,
        ],
        ModelModality::Video => &[
            Capability::Video,
            Capability::ImageToVideo,
            Capability::FirstLastFrame,
            Capability::ReferenceToVideo,
        ],
    }
}

fn default_caps_for(modality: ModelModality) -> Vec<Capability> {
    match modality {
        ModelModality::Text => vec![Capability::Chat],
        ModelModality::Audio => vec![Capability::Speech],
        ModelModality::Image => vec![Capability::Image],
        ModelModality::Video => vec![Capability::Video],
    }
}

impl ModelModalState {
    pub fn for_new(
        domain: ProviderKind,
        profile: &Profile,
        default_proto: Option<ChatProtocol>,
    ) -> Self {
        let (modality, protocol) = match domain {
            ProviderKind::Text => (ModelModality::Text, profile.effective_chat_protocol()),
            ProviderKind::Media => {
                let (m, _) = discovery::infer_default_modality_and_protocol(profile, default_proto);
                let media_mod = if m == ModelModality::Text {
                    ModelModality::Image
                } else {
                    m
                };
                (media_mod, ChatProtocol::ChatCompletions)
            }
        };
        Self {
            domain,
            editing_index: None,
            id_edit: TextEdit::new(""),
            label_edit: TextEdit::new(""),
            modality,
            capabilities: default_caps_for(modality),
            protocol,
            language: super::text_state::TextDraft::new(profile, None),
            supports_vision: false,
            supports_tools: false,
            context_window_edit: TextEdit::new(""),
            max_output_edit: TextEdit::new(""),
            voices_edit: TextEdit::new(""),
            durations_edit: TextEdit::new(""),
            aspect_ratios_edit: TextEdit::new(""),
            resolutions_edit: TextEdit::new(""),
            max_images_edit: TextEdit::new(""),
            max_videos_edit: TextEdit::new(""),
            audio_control: AudioControl::Unknown,
            video_profiles: Vec::new(),
            vp_seconds_edit: TextEdit::new(""),
            vp_resolution_edit: TextEdit::new(""),
            vp_ratios_edit: TextEdit::new(""),
            make_default: false,
            show_advanced: false,
            error: None,
        }
    }

    pub fn for_edit(domain: ProviderKind, profile: &Profile, idx: usize) -> Option<Self> {
        let m = profile.models.get(idx)?;
        let tm = m.text_model.as_ref();
        let modality = match domain {
            ProviderKind::Text => ModelModality::Text,
            ProviderKind::Media if m.modality == ModelModality::Text => ModelModality::Image,
            ProviderKind::Media => m.modality,
        };
        let caps = if m.capabilities.is_empty() || m.modality != modality {
            default_caps_for(modality)
        } else {
            m.capabilities.clone()
        };
        Some(Self {
            domain,
            editing_index: Some(idx),
            id_edit: TextEdit::new(m.id.clone()),
            // The catalog may have copied the ID into the optional label.
            // Treat it as an inherited name, just like the model list does.
            label_edit: TextEdit::new(if domain == ProviderKind::Text && m.label.trim() == m.id {
                ""
            } else {
                &m.label
            }),
            modality,
            capabilities: caps,
            protocol: if domain == ProviderKind::Text {
                profile.effective_chat_protocol()
            } else {
                tm.map_or(ChatProtocol::ChatCompletions, |t| t.protocol)
            },
            language: super::text_state::TextDraft::new(profile, Some(m)),
            supports_vision: tm.is_some_and(|t| t.supports_vision),
            supports_tools: tm.is_some_and(|t| t.supports_tools),
            context_window_edit: TextEdit::new(
                tm.and_then(|t| t.context_window)
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            ),
            max_output_edit: TextEdit::new(
                tm.and_then(|t| t.max_output_tokens)
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            ),
            voices_edit: TextEdit::new(format_csv_strings(&m.voices)),
            durations_edit: TextEdit::new(format_csv_u32(&m.durations)),
            aspect_ratios_edit: TextEdit::new(format_csv_strings(&m.aspect_ratios)),
            resolutions_edit: TextEdit::new(format_csv_strings(&m.resolutions)),
            max_images_edit: TextEdit::new(
                m.max_input_images
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            ),
            max_videos_edit: TextEdit::new(
                m.max_input_videos
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            ),
            audio_control: m.audio_control,
            video_profiles: m.video_profiles.clone(),
            vp_seconds_edit: TextEdit::new(""),
            vp_resolution_edit: TextEdit::new(""),
            vp_ratios_edit: TextEdit::new(""),
            make_default: !profile.model.trim().is_empty() && profile.model.trim() == m.id,
            show_advanced: false,
            error: None,
        })
    }

    pub fn has_image_caps(&self) -> bool {
        self.modality.is_picture() && self.capabilities.iter().any(|c| c.image())
    }

    pub fn has_video_caps(&self) -> bool {
        self.modality.is_picture() && self.capabilities.iter().any(|c| c.video())
    }

    pub fn visible_caps(&self) -> Vec<Capability> {
        match self.modality {
            ModelModality::Text => vec![Capability::Chat],
            ModelModality::Audio => vec![
                Capability::Speech,
                Capability::Music,
                Capability::SoundEffect,
            ],
            ModelModality::Image | ModelModality::Video => {
                let mut out = Vec::new();
                if self.has_image_caps() {
                    out.extend(allowed_caps(ModelModality::Image));
                }
                if self.has_video_caps() {
                    out.extend(allowed_caps(ModelModality::Video));
                }
                if out.is_empty() {
                    out.extend(allowed_caps(self.modality));
                }
                out
            }
        }
    }

    #[cfg(test)]
    pub fn set_modality(&mut self, modality: ModelModality) {
        if self.modality == modality {
            return;
        }
        match self.domain {
            ProviderKind::Text if modality != ModelModality::Text => return,
            ProviderKind::Media if modality == ModelModality::Text => return,
            _ => {}
        }
        self.modality = modality;
        self.capabilities = default_caps_for(modality);
        self.error = None;
    }

    /// Interactive toggle for media model categories: Image and Video can be
    /// enabled together on one model; Audio remains mutually exclusive.
    pub fn toggle_media_modality(&mut self, target: ModelModality) {
        if self.domain != ProviderKind::Media || target == ModelModality::Text {
            return;
        }
        match target {
            ModelModality::Audio => {
                if self.modality != ModelModality::Audio {
                    self.modality = ModelModality::Audio;
                    self.capabilities = vec![Capability::Speech];
                }
            }
            ModelModality::Image => {
                if self.modality == ModelModality::Audio {
                    self.modality = ModelModality::Image;
                    self.capabilities = vec![Capability::Image];
                } else if self.has_image_caps() {
                    if self.has_video_caps() {
                        self.capabilities.retain(|c| !c.image());
                        self.modality = ModelModality::Video;
                    }
                } else {
                    self.capabilities.insert(0, Capability::Image);
                }
            }
            ModelModality::Video => {
                if self.modality == ModelModality::Audio {
                    self.modality = ModelModality::Video;
                    self.capabilities = vec![Capability::Video];
                } else if self.has_video_caps() {
                    if self.has_image_caps() {
                        self.capabilities.retain(|c| !c.video());
                        self.modality = ModelModality::Image;
                    }
                } else {
                    self.capabilities.push(Capability::Video);
                    self.modality = ModelModality::Video;
                }
            }
            ModelModality::Text => return,
        }
        self.error = None;
    }

    pub fn toggle_capability(&mut self, cap: Capability) {
        let allowed = match self.modality {
            ModelModality::Text => cap == Capability::Chat,
            ModelModality::Audio => cap.audio(),
            ModelModality::Image | ModelModality::Video => cap.picture(),
        };
        if !allowed {
            return;
        }
        if self.capabilities.contains(&cap) {
            if self.capabilities.len() > 1 {
                self.capabilities.retain(|c| *c != cap);
            }
        } else {
            self.capabilities.push(cap);
        }
        if self.modality.is_picture() {
            self.modality = if self.capabilities.iter().any(|c| c.video()) {
                ModelModality::Video
            } else {
                ModelModality::Image
            };
        }
        self.error = None;
    }

    pub fn reset_defaults(&mut self) {
        self.capabilities = if self.has_image_caps() && self.has_video_caps() {
            vec![Capability::Image, Capability::Video]
        } else {
            default_caps_for(self.modality)
        };
        self.supports_vision = false;
        self.supports_tools = false;
        self.context_window_edit = TextEdit::new("");
        self.max_output_edit = TextEdit::new("");
        if self.modality == ModelModality::Text {
            self.reset_language();
        }
        self.voices_edit = TextEdit::new("");
        self.durations_edit = TextEdit::new("");
        self.aspect_ratios_edit = TextEdit::new("");
        self.resolutions_edit = TextEdit::new("");
        self.max_images_edit = TextEdit::new("");
        self.max_videos_edit = TextEdit::new("");
        self.audio_control = AudioControl::Unknown;
        self.video_profiles.clear();
        self.vp_seconds_edit = TextEdit::new("");
        self.vp_resolution_edit = TextEdit::new("");
        self.vp_ratios_edit = TextEdit::new("");
        self.error = None;
    }

    pub fn add_video_profile(&mut self) -> Result<(), String> {
        let draft = VideoProfileDraft {
            seconds: self.vp_seconds_edit.text.clone(),
            resolution: self.vp_resolution_edit.text.clone(),
            aspect_ratios: self.vp_ratios_edit.text.clone(),
        };
        let (seconds, resolution, aspect_ratios) = draft.parse()?;
        let vp = VideoProfile {
            seconds,
            resolution,
            aspect_ratios,
        };
        vp.validate()?;
        if let Some(existing) = self
            .video_profiles
            .iter_mut()
            .find(|row| row.seconds == vp.seconds && row.resolution == vp.resolution)
        {
            existing.aspect_ratios = vp.aspect_ratios;
        } else {
            self.video_profiles.push(vp);
        }
        self.vp_seconds_edit = TextEdit::new("");
        self.vp_resolution_edit = TextEdit::new("");
        self.vp_ratios_edit = TextEdit::new("");
        self.error = None;
        Ok(())
    }

    pub fn remove_video_profile(&mut self, idx: usize) {
        if idx < self.video_profiles.len() {
            self.video_profiles.remove(idx);
        }
    }

    pub fn build_entry(&self) -> Result<ModelEntry, String> {
        let id = self.id_edit.text.trim();
        if id.is_empty() {
            return Err("请输入模型 ID".into());
        }
        if id.len() > 256 || id.chars().any(char::is_control) {
            return Err("模型 ID 无效或超过 256 字节".into());
        }
        let label = self.label_edit.text.trim();
        if label.chars().count() > 80 || label.chars().any(char::is_control) {
            return Err("模型显示名称不能超过 80 个字符".into());
        }
        let effective_modality = if self.modality.is_picture() {
            if self.capabilities.iter().any(|c| c.video()) {
                ModelModality::Video
            } else {
                ModelModality::Image
            }
        } else {
            self.modality
        };
        let mut entry = ModelEntry::new(id.to_owned(), effective_modality);
        entry.label = label.to_owned();
        entry.capabilities = self.capabilities.clone();
        match effective_modality {
            ModelModality::Text => {
                entry.text_model = Some(self.build_text()?);
            }
            ModelModality::Audio => {
                entry.voices = parse_csv_voices(&self.voices_edit.text)?;
                let allows_dur = entry
                    .capabilities
                    .iter()
                    .any(|c| matches!(c, Capability::Music | Capability::SoundEffect));
                entry.durations = if allows_dur {
                    parse_csv_durations(&self.durations_edit.text)?
                } else {
                    Vec::new()
                };
            }
            ModelModality::Image => {
                entry.aspect_ratios = parse_csv_strings(&self.aspect_ratios_edit.text, 32, 32)?;
                entry.resolutions = parse_csv_strings(&self.resolutions_edit.text, 64, 32)?;
                entry.max_input_images =
                    parse_opt_usize(&self.max_images_edit.text, "参考图上限", 16)?;
            }
            ModelModality::Video => {
                entry.aspect_ratios = parse_csv_strings(&self.aspect_ratios_edit.text, 32, 32)?;
                entry.resolutions = parse_csv_strings(&self.resolutions_edit.text, 64, 32)?;
                entry.durations = parse_csv_durations(&self.durations_edit.text)?;
                entry.max_input_images =
                    parse_opt_usize(&self.max_images_edit.text, "参考图上限", 16)?;
                entry.max_input_videos =
                    parse_opt_usize(&self.max_videos_edit.text, "参考视频上限", 8)?;
                entry.audio_control = self.audio_control;
                entry.video_profiles = self.video_profiles.clone();
            }
        }
        entry.validate()?;
        Ok(entry)
    }
}

impl Form {
    pub fn clear_blur_tracking(&mut self) {
        self.last_focused_field = None;
        self.password_was_focused = false;
        self.rename_was_focused = false;
    }

    pub fn open_model_modal_new(&mut self) {
        self.clear_blur_tracking();
        self.model_modal = Some(ModelModalState::for_new(
            self.domain,
            &self.profile,
            self.settings_state.discovery_protocol,
        ));
        self.set_dialog_endpoint();
    }

    pub fn open_model_modal_edit(&mut self, idx: usize) {
        if let Some(mut modal) = ModelModalState::for_edit(self.domain, &self.profile, idx) {
            self.clear_blur_tracking();
            modal.load_smart_hints();
            self.model_modal = Some(modal);
            self.set_dialog_endpoint();
        }
    }

    pub fn cancel_model_modal(&mut self) {
        self.model_modal = None;
    }

    pub fn cancel_catalog_modal(&mut self) {
        self.catalog_modal = None;
    }

    pub fn commit_catalog_modal(&mut self) -> usize {
        let Some(modal) = self.catalog_modal.take() else {
            return 0;
        };
        let (default_mod, default_proto) = match self.domain {
            ProviderKind::Text => (ModelModality::Text, self.profile.effective_chat_protocol()),
            ProviderKind::Media => {
                let (m, _) = discovery::infer_default_modality_and_protocol(
                    &self.profile,
                    self.settings_state.discovery_protocol,
                );
                let media_mod = if m == ModelModality::Text {
                    ModelModality::Image
                } else {
                    m
                };
                (media_mod, ChatProtocol::ChatCompletions)
            }
        };
        let mut added = 0usize;
        for row in modal.entries {
            if row.already_added || !modal.selected.contains(&row.id) {
                continue;
            }
            if self.profile.models.iter().any(|m| m.id == row.id) {
                continue;
            }
            let entry = if self.domain == ProviderKind::Media
                && let Some(mut disc) = row.discovered_entry
            {
                if disc.modality == ModelModality::Text {
                    continue;
                }
                disc.enabled = true;
                disc.source = ModelSource::Catalog;
                if disc.label.trim().is_empty() {
                    let lbl = row.display_name.trim();
                    disc.label = if lbl.is_empty() {
                        row.id.chars().take(80).collect()
                    } else {
                        lbl.chars().take(80).collect()
                    };
                }
                disc
            } else {
                let mut e = ModelEntry::new(row.id.clone(), default_mod);
                e.source = ModelSource::Catalog;
                e.enabled = true;
                let lbl = row.display_name.trim();
                e.label = if lbl.is_empty() {
                    row.id.chars().take(80).collect()
                } else {
                    lbl.chars().take(80).collect()
                };
                if default_mod == ModelModality::Text {
                    let mut tm = row.text_meta.unwrap_or_default();
                    tm.protocol = default_proto;
                    e.text_model = Some(tm);
                }
                e
            };
            self.profile.models.push(entry);
            added += 1;
        }
        if added > 0 {
            self.profile.sync_capabilities_from_models();
        }
        added
    }

    pub fn refresh_catalog_entries(&mut self, catalog: &[CatalogModel]) -> bool {
        if self.domain != ProviderKind::Media {
            return false;
        }
        let mut changed = false;
        for existing in &mut self.profile.models {
            if existing.source != ModelSource::Catalog {
                continue;
            }
            let Some(disc) = catalog
                .iter()
                .find(|c| c.id == existing.id)
                .and_then(|c| c.discovered.as_ref())
            else {
                continue;
            };
            if disc.modality == ModelModality::Text {
                continue;
            }
            let mut next = disc.clone();
            next.enabled = existing.enabled;
            next.source = ModelSource::Catalog;
            next.unlisted = existing.unlisted;
            if next.label.trim().is_empty() && !existing.label.trim().is_empty() {
                next.label = existing.label.clone();
            }
            if *existing != next {
                *existing = next;
                changed = true;
            }
        }
        if changed {
            self.profile.sync_capabilities_from_models();
        }
        changed
    }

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
            } else if self.domain == ProviderKind::Text {
                // A manually renamed ID is no longer the original catalog row.
                entry.source = ModelSource::Manual;
            }
            if prev.modality.is_picture() && entry.supports_image() {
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

    pub fn legacy_credential_note(&self) -> Option<String> {
        if self.api_key_cleared || !self.password.is_empty() {
            return None;
        }
        match self.profile.credential.as_ref()? {
            Credential::Env(name) => Some(format!(
                "当前使用配置中的环境变量 {name}；输入新密钥将改存系统凭据管理器"
            )),
            Credential::File(path) => Some(format!(
                "当前使用配置中的密钥文件 {}；输入新密钥将改存系统凭据管理器",
                path.display()
            )),
            Credential::Keychain(_) => None,
        }
    }

    pub fn has_saved_keychain(&self) -> bool {
        !self.api_key_cleared && matches!(self.profile.credential, Some(Credential::Keychain(_)))
    }

    pub fn has_any_saved_credential(&self) -> bool {
        !self.api_key_cleared && self.profile.credential.is_some()
    }

    pub fn clear_api_key(&mut self) {
        self.password.clear_and_hide();
        self.api_key_cleared = true;
        self.auth = Auth::None;
        self.profile.credential = None;
        self.fields[Field::Key as usize] = TextEdit::new("");
    }

    pub fn resolve_save_password(&self) -> Option<SecretString> {
        if self.password.is_empty() {
            None
        } else {
            Some(
                self.password
                    .expose_secret(|v| SecretString::new(v.to_owned())),
            )
        }
    }

    pub fn begin_rename(&mut self) {
        self.renaming = true;
        self.rename_edit = TextEdit::new(self.fields[Field::Name as usize].text.clone());
    }

    pub fn commit_rename(&mut self) -> bool {
        let trimmed = self.rename_edit.text.trim().to_owned();
        if trimmed.is_empty() {
            self.cancel_rename();
            return false;
        }
        if trimmed.chars().count() > 64 || trimmed.contains(['\n', '\r']) {
            self.field_errors.insert(
                Field::Name,
                "服务名称需在 1 至 64 个字符内且不含换行".into(),
            );
            return false;
        }
        let changed = self.value(Field::Name) != trimmed;
        self.profile.name = trimmed.clone();
        self.fields[Field::Name as usize] = TextEdit::new(trimmed);
        self.field_errors.remove(&Field::Name);
        self.renaming = false;
        self.rename_was_focused = false;
        changed
    }

    pub fn cancel_rename(&mut self) {
        self.renaming = false;
        self.rename_was_focused = false;
        self.rename_edit = TextEdit::new(self.fields[Field::Name as usize].text.clone());
        self.field_errors.remove(&Field::Name);
    }

    pub fn current_fingerprint(&self) -> u64 {
        form_fingerprint(self)
    }

    pub fn is_dirty(&self) -> bool {
        !self.password.is_empty()
            || self.api_key_cleared
            || self.current_fingerprint() != self.saved_fingerprint
    }

    pub fn mark_saved(&mut self, mut profile: Profile, clear_password: bool) {
        self.domain = profile.effective_kind();
        profile.kind = Some(self.domain);
        self.profile = profile;
        self.cred_status = self
            .profile
            .credential
            .as_ref()
            .map_or(CredentialStatus::None, Credential::status);
        self.existing = true;
        self.changed_default = false;
        self.api_key_cleared = false;
        if clear_password {
            self.password.clear_and_hide();
        }
        self.auth = match &self.profile.credential {
            Some(Credential::Keychain(_)) => Auth::Password,
            Some(Credential::File(_)) => Auth::File,
            Some(Credential::Env(_)) => Auth::Environment,
            None => Auth::None,
        };
        self.field_errors.clear();
        self.saved_fingerprint = self.current_fingerprint();
    }

    pub fn poll_blur(&mut self) -> bool {
        if self.catalog_modal.is_some() || self.model_modal.is_some() {
            return false;
        }
        let prev_field = self.last_focused_field;
        let prev_pw = self.password_was_focused;
        let prev_rename = self.rename_was_focused;
        let cur_field = WATCHED_BLUR_FIELDS
            .iter()
            .copied()
            .find(|&f| self.fields[f as usize].focused);
        let cur_pw = self.password.is_focused();
        let cur_rename = self.renaming && self.rename_edit.focused;
        self.last_focused_field = cur_field;
        self.password_was_focused = cur_pw;
        self.rename_was_focused = cur_rename;
        let mut should_save =
            prev_field.is_some_and(|pf| cur_field != Some(pf)) || (prev_pw && !cur_pw);
        if prev_rename && !cur_rename && self.renaming {
            should_save |= self.commit_rename();
        }
        should_save
    }
}
