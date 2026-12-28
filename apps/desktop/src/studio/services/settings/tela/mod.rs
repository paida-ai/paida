//! Model-local Tela settings. The generic model form and the H3 draft coexist
//! until Save. Switching views, previewing the conversion or cancelling does
//! not write to the profile or contact a provider.
mod formats;
mod view;

use super::Studio;
use super::state::ModelModalState;
use paida_feature_settings::{format_csv_u32, parse_csv_durations, parse_opt_usize};
use paida_generation::{
    AudioControl, Capability, Dimensions, Driver, ImageSizeProfile, ModelEntry, ModelModality,
    Profile, ProviderKind, TelaModel,
};
use rune::TextEdit;
use std::collections::HashSet;

pub(super) use view::{TABS_H, basic, page, picker, tabs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Basic,
    Spec,
    Refs,
}

struct Format {
    ratio: TextEdit,
    label: TextEdit,
    width: TextEdit,
    height: TextEdit,
}

impl Format {
    fn from_profile(p: &ImageSizeProfile) -> Self {
        Self {
            ratio: TextEdit::new(p.ratio.clone()),
            label: TextEdit::new(p.resolution.clone()),
            width: TextEdit::new(p.dimensions.width.to_string()),
            height: TextEdit::new(p.dimensions.height.to_string()),
        }
    }

    fn blank() -> Self {
        Self {
            ratio: TextEdit::new(""),
            label: TextEdit::new(""),
            width: TextEdit::new(""),
            height: TextEdit::new(""),
        }
    }

    fn parse(&self) -> Result<ImageSizeProfile, String> {
        let size = |field: &TextEdit| {
            field
                .text
                .trim()
                .parse::<u32>()
                .map_err(|_| "请填写整数像素")
        };
        let ratio = self.ratio.text.trim();
        let resolution = self.label.text.trim();
        if ratio.is_empty() || resolution.is_empty() {
            return Err("请填全画幅与分辨率档位".into());
        }
        let dimensions = Dimensions {
            width: size(&self.width)?,
            height: size(&self.height)?,
        }
        .checked()?;
        if !dimensions.width.is_multiple_of(32) || !dimensions.height.is_multiple_of(32) {
            return Err("宽高均需为 32 的倍数".into());
        }
        Ok(ImageSizeProfile {
            ratio: ratio.into(),
            resolution: resolution.into(),
            dimensions,
        })
    }
}

pub(super) struct Editor {
    enabled: bool,
    tab: Tab,
    model: ModelEntry,
    formats: Vec<Format>,
    primary: usize,
    current: usize,
    expanded: Option<usize>,
    seconds: TextEdit,
    durations: TextEdit,
    images: TextEdit,
    videos: TextEdit,
    audios: TextEdit,
    generate_audio: bool,
    force_reference_audio: bool,
}

impl Editor {
    pub(super) fn new(profile: &Profile, original: Option<&ModelEntry>) -> Option<Box<Self>> {
        if profile.driver != Driver::Tela || profile.effective_kind() != ProviderKind::Media {
            return None;
        }
        let selected = original.filter(|m| m.modality.is_picture()).cloned();
        let mut entry =
            selected.unwrap_or_else(|| ModelEntry::new(String::new(), ModelModality::Video));
        let enabled = entry.tela.is_some();
        if !enabled {
            entry.enable_tela_h3();
            Self::inherit_limits(&mut entry, original, profile);
        }
        Some(Box::new(Self::draft(entry, enabled)))
    }

    // Explicitly opting in does not discard narrower manual limits. Legacy
    // connection defaults only choose among usable model-specific options.
    fn inherit_limits(entry: &mut ModelEntry, original: Option<&ModelEntry>, profile: &Profile) {
        let Some(config) = entry.tela.as_mut() else {
            return;
        };
        if let Some(original) = original.filter(|m| m.modality.is_picture()) {
            if let Some(n) = original.max_input_images {
                entry.max_input_images = Some(n);
            }
            if let Some(n) = original.max_input_videos {
                entry.max_input_videos = Some(n.min(3));
            }
            let durations = original.legal_video_durations();
            if !durations.is_empty() {
                entry.durations = durations;
            }
            entry.video_profiles = original.video_profiles.clone();
            entry.image_profiles = original.image_profiles.clone();
            entry.aspect_ratios = original.aspect_ratios.clone();
            entry.resolutions = original.resolutions.clone();
            let mut narrowed = config.formats.clone();
            narrowed.retain(|f| {
                (entry.aspect_ratios.is_empty() || entry.aspect_ratios.contains(&f.ratio))
                    && (entry.resolutions.is_empty() || entry.resolutions.contains(&f.resolution))
                    && (original.video_profiles.is_empty()
                        || original
                            .validate_video_combo(None, Some(&f.resolution), Some(&f.ratio))
                            .is_ok())
            });
            if !narrowed.is_empty() {
                config.formats = narrowed;
            }
        }
        if let Some(n) = profile.seconds.filter(|n| entry.durations.contains(n)) {
            config.default_seconds = n;
        } else if !entry.durations.contains(&config.default_seconds)
            && let Some(first) = entry.durations.first()
        {
            config.default_seconds = *first;
        }
        if let Some(i) = profile.size.and_then(|size| config.format_index(size)) {
            let first = config.formats.remove(i);
            config.formats.insert(0, first);
        }
    }

    fn draft(mut model: ModelEntry, enabled: bool) -> Self {
        let config = model.tela.take().unwrap_or_default();
        let count = |n: Option<usize>| TextEdit::new(n.map(|v| v.to_string()).unwrap_or_default());
        Self {
            enabled,
            tab: Tab::Basic,
            formats: config.formats.iter().map(Format::from_profile).collect(),
            primary: 0,
            current: 0,
            expanded: None,
            seconds: TextEdit::new(config.default_seconds.to_string()),
            durations: TextEdit::new(format_csv_u32(&model.durations)),
            images: count(model.max_input_images),
            videos: count(model.max_input_videos),
            audios: TextEdit::new(config.max_input_audios.to_string()),
            generate_audio: config.generate_audio,
            force_reference_audio: config.force_reference_audio,
            model,
        }
    }

    pub(super) fn reset(&mut self) {
        let mut entry = ModelEntry::new(String::new(), ModelModality::Video);
        entry.enable_tela_h3();
        *self = Self::draft(entry, true);
    }

    pub(super) fn show_basic(&self) -> bool {
        self.tab == Tab::Basic
    }

    pub(super) fn scroll_key(&self) -> &'static str {
        match self.tab {
            Tab::Basic => "cfg-model-dialog-scroll",
            Tab::Spec => "cfg-tela-spec-scroll",
            Tab::Refs => "cfg-tela-refs-scroll",
        }
    }

    fn add_format(&mut self) {
        self.formats.insert(0, Format::blank());
        self.current = 0;
        self.expanded = Some(0);
        if self.formats.len() > 1 {
            self.primary += 1;
        }
    }

    fn remove_format(&mut self, idx: usize) {
        if idx >= self.formats.len() || self.formats.len() <= 1 {
            return;
        }
        self.formats.remove(idx);
        self.current = idx.min(self.formats.len() - 1);
        if self.primary == idx {
            self.primary = 0;
        } else if idx < self.primary {
            self.primary -= 1;
        }
        self.expanded = None;
    }

    fn formats(&self) -> Result<Vec<ImageSizeProfile>, String> {
        if self.primary >= self.formats.len() {
            return Err("请至少保留一个默认画幅".into());
        }
        let mut formats = Vec::new();
        let mut names = HashSet::new();
        for (idx, row) in self.formats.iter().enumerate() {
            let parsed = row
                .parse()
                .map_err(|msg| format!("第 {} 个规格，{msg}", idx + 1))?;
            if !names.insert((row.ratio.text.trim(), row.label.text.trim())) {
                return Err(format!("第 {} 个规格的画幅与分辨率档位重复", idx + 1));
            }
            formats.push(parsed);
        }
        // Ordered by preference on disk. Keep every other slot in display order.
        let primary = formats.remove(self.primary);
        formats.insert(0, primary);
        Ok(formats)
    }

    fn default_seconds(&self) -> Result<u32, String> {
        self.seconds
            .text
            .trim()
            .parse()
            .ok()
            .filter(|s| (1..=600).contains(s))
            .ok_or_else(|| "默认时长需要填写 1 至 600 的整数秒".into())
    }

    /// An invalid cell can live in a different resolution group when Save
    /// is pressed. Bring the row back without discarding any pending edits.
    pub(super) fn reveal_issue(&mut self) {
        let mut seen = HashSet::new();
        for (i, row) in self.formats.iter().enumerate() {
            if row.parse().is_err() || !seen.insert((row.ratio.text.trim(), row.label.text.trim()))
            {
                self.current = i;
                self.expanded = Some(i);
                self.tab = Tab::Spec;
                return;
            }
        }
        if self.model.supports_video() {
            let legal = self
                .default_seconds()
                .ok()
                .zip(parse_csv_durations(&self.durations.text).ok());
            if legal.is_none_or(|(sec, list)| !list.is_empty() && !list.contains(&sec)) {
                self.tab = Tab::Spec;
            } else if parse_opt_usize(&self.images.text, "", 16).is_err()
                || parse_opt_usize(&self.videos.text, "", 3).is_err()
                || !matches!(parse_opt_usize(&self.audios.text, "", 3), Ok(Some(_)))
            {
                self.tab = Tab::Refs;
            }
        }
    }

    fn capabilities(&self) -> &[Capability] {
        &self.model.capabilities
    }

    fn toggle_capability(&mut self, cap: Capability) {
        let enabled = self.capabilities().contains(&cap);
        if enabled && self.capabilities().len() > 1 {
            self.model.capabilities.retain(|&c| c != cap);
        } else if !enabled {
            self.model.capabilities.push(cap);
            if cap.video() && self.model.audio_control == AudioControl::Unknown {
                self.model.audio_control = AudioControl::Toggle;
            }
        }
    }

    pub(super) fn model_entry(&self, id: &str, label: &str) -> Result<ModelEntry, String> {
        let mut entry = self.model.clone();
        entry.id = id.into();
        entry.label = label.into();
        let has_video = entry.supports_video();
        if has_video {
            entry.modality = ModelModality::Video;
            entry.durations = parse_csv_durations(&self.durations.text)?;
            if !entry.durations.is_empty() && !entry.durations.contains(&self.default_seconds()?) {
                return Err("请把默认时长加入可选秒数".into());
            }
        } else {
            entry.modality = ModelModality::Image;
            entry.audio_control = AudioControl::Unsupported;
            entry.durations.clear();
            entry.video_profiles.clear();
        }
        if !entry.supports_image() {
            entry.image_profiles.clear();
            entry.edit_profiles.clear();
        }
        let max_input_audios = if entry.capabilities.contains(&Capability::ReferenceToVideo) {
            entry.max_input_images = parse_opt_usize(&self.images.text, "参考图上限", 16)?;
            entry.max_input_videos = parse_opt_usize(&self.videos.text, "参考视频上限", 3)?;
            parse_opt_usize(&self.audios.text, "参考音频上限", 3)?.ok_or("请输入参考音频上限")?
        } else {
            // Hidden fields are not additional requirements for an anchor or image.
            if let Ok(n) = parse_opt_usize(&self.images.text, "", 16) {
                entry.max_input_images = n;
            }
            self.audios
                .text
                .trim()
                .parse()
                .ok()
                .filter(|n| *n <= 3)
                .unwrap_or(0)
        };
        let generate_audio = match entry.audio_control {
            AudioControl::AlwaysOn => true,
            AudioControl::Unsupported => false,
            _ => self.generate_audio,
        };
        entry.tela = Some(TelaModel {
            formats: self.formats()?,
            default_seconds: if has_video {
                self.default_seconds()?
            } else {
                self.default_seconds()
                    .unwrap_or_else(|_| TelaModel::default().default_seconds)
            },
            max_input_audios,
            generate_audio,
            force_reference_audio: self.force_reference_audio && has_video,
        });
        entry.validate()?;
        Ok(entry)
    }
}

/// Build a credential-free preview of the draft with the same selectable
/// routes as the production picker, even if this connection is disabled.
fn unavailable(entry: &ModelEntry, max_references: Option<usize>) -> Vec<Capability> {
    let mut candidate = Profile::new(Driver::Tela, String::new());
    candidate.max_references = max_references;
    let mut model = entry.clone();
    model.enabled = true;
    candidate.models.push(model);
    candidate.sync_capabilities_from_models();
    candidate
        .capabilities
        .iter()
        .copied()
        .filter(|cap| !candidate.supports_model_route(&entry.id, *cap))
        .collect()
}

/// Validate exactly the fields that the outer form will persist. The
/// connection may still have an unapplied edit in its advanced JSON field.
pub(super) fn check_entry(
    form: &crate::studio::services::Form,
    entry: &ModelEntry,
) -> Result<(), String> {
    if entry.tela.is_none() {
        return Ok(());
    }
    let mut candidate = Profile::new(form.profile.driver, String::new());
    candidate.max_references = form.profile.max_references;
    let raw = form.value(crate::studio::services::Field::Extra);
    if !raw.is_empty() {
        candidate.options = serde_json::from_str(raw).map_err(|_| "扩展参数需为 JSON 对象")?;
    }
    candidate.check_tela_options(entry).map_err(|reason| {
        if unavailable(entry, candidate.max_references).len() == entry.capabilities.len() {
            "当前规格与素材上限下没有可用的 H3 生成方式。请核对原模型限制，或点「恢复默认」重新设置。".into()
        } else {
            reason
        }
    })
}

impl ModelModalState {
    pub(super) fn active_tela(&self) -> Option<&Editor> {
        self.tela.as_deref().filter(|e| e.enabled)
    }
    pub(super) fn active_tela_mut(&mut self) -> Option<&mut Editor> {
        self.tela.as_deref_mut().filter(|e| e.enabled)
    }
}

pub(super) fn pending_profile(form: &crate::studio::services::Form) -> Option<Profile> {
    if form.profile.driver != Driver::Tela || !form.shows_media_fallback() {
        return None;
    }
    let (size, seconds, limit) = form.media_defaults().ok()?;
    let mut p = Profile::new(Driver::Tela, form.profile.id.clone());
    p.capabilities = form.profile.capabilities.clone();
    p.size = size;
    p.seconds = seconds;
    p.max_references = limit;
    Some(p)
}

fn connection_limit(form: &crate::studio::services::Form) -> Option<usize> {
    form.media_defaults()
        .map(|(_, _, max)| max)
        .unwrap_or(form.profile.max_references)
}
