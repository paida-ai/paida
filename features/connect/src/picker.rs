//! Strict modality- and capability-aware model picker state.
//! Never leaks `Text` or `Audio` models into image/video creation pickers.
use paida_kit::chat::ChatProtocol;

/// Modality projection matching `paida_generation::ModelModality`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PickerModality {
    Text,
    Audio,
    Image,
    Video,
}

impl PickerModality {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "文本",
            Self::Audio => "音频",
            Self::Image => "图片",
            Self::Video => "视频",
        }
    }

    pub const fn is_picture(self) -> bool {
        matches!(self, Self::Image | Self::Video)
    }
}

/// Capability projection matching `paida_generation::Capability`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PickerCapability {
    Chat,
    Speech,
    Music,
    SoundEffect,
    Image,
    Edit,
    Inpaint,
    Panorama,
    Video,
    ImageToVideo,
    FirstLastFrame,
    ReferenceToVideo,
}

impl PickerCapability {
    pub const fn allowed_in(self, modality: PickerModality) -> bool {
        match modality {
            PickerModality::Text => matches!(self, Self::Chat),
            PickerModality::Audio => matches!(self, Self::Speech | Self::Music | Self::SoundEffect),
            PickerModality::Image => matches!(
                self,
                Self::Image
                    | Self::Edit
                    | Self::Inpaint
                    | Self::Panorama
                    | Self::Video
                    | Self::ImageToVideo
                    | Self::FirstLastFrame
                    | Self::ReferenceToVideo
            ),
            PickerModality::Video => matches!(
                self,
                Self::Video | Self::ImageToVideo | Self::FirstLastFrame | Self::ReferenceToVideo
            ),
        }
    }

    pub const fn is_video(self) -> bool {
        matches!(
            self,
            Self::Video | Self::ImageToVideo | Self::FirstLastFrame | Self::ReferenceToVideo
        )
    }

    pub const fn is_image(self) -> bool {
        matches!(
            self,
            Self::Image | Self::Edit | Self::Inpaint | Self::Panorama
        )
    }

    pub const fn is_audio(self) -> bool {
        matches!(self, Self::Speech | Self::Music | Self::SoundEffect)
    }
}

/// Read-only picker projection of one declared model entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerModel {
    pub id: String,
    pub label: String,
    pub modality: PickerModality,
    pub capabilities: Vec<PickerCapability>,
    pub protocol: Option<ChatProtocol>,
    pub tags: Vec<String>,
    pub unlisted: bool,
}

impl PickerModel {
    pub fn display_name(&self) -> &str {
        if self.label.trim().is_empty() {
            &self.id
        } else {
            &self.label
        }
    }

    /// True only when both modality and declared capabilities strictly match `cap`.
    pub fn supports_capability(&self, cap: PickerCapability) -> bool {
        self.capabilities.contains(&cap) && cap.allowed_in(self.modality)
    }

    /// True only when the model strictly serves the requested picker `modality`.
    /// Never matches `Text` or `Audio` models inside `Image` or `Video` pickers.
    pub fn matches_modality(&self, modality: PickerModality) -> bool {
        match modality {
            PickerModality::Text => {
                self.modality == PickerModality::Text
                    && self.capabilities.contains(&PickerCapability::Chat)
            }
            PickerModality::Audio => {
                self.modality == PickerModality::Audio
                    && self.capabilities.iter().any(|c| c.is_audio())
            }
            PickerModality::Image => {
                self.modality == PickerModality::Image
                    && self.capabilities.iter().any(|c| c.is_image())
            }
            PickerModality::Video => {
                (self.modality == PickerModality::Video || self.modality == PickerModality::Image)
                    && self.capabilities.iter().any(|c| c.is_video())
            }
        }
    }
}

/// Read-only picker projection of one configured provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerProvider {
    pub id: String,
    pub name: String,
    pub driver_label: String,
    pub enabled: bool,
    pub is_plugin: bool,
    pub models: Vec<PickerModel>,
}

/// Grouped filtered models belonging to one enabled provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerGroup<'a> {
    pub provider: &'a PickerProvider,
    pub models: Vec<&'a PickerModel>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerSelection {
    pub service_id: String,
    pub model_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickerState {
    pub query: String,
    pub selection: Option<PickerSelection>,
}

impl PickerState {
    pub fn set_query(&mut self, query: String) {
        self.query = query;
    }

    /// Filters enabled providers and models strictly by `modality` and search query.
    pub fn groups_for_modality<'a>(
        &self,
        providers: &'a [PickerProvider],
        modality: PickerModality,
    ) -> Vec<PickerGroup<'a>> {
        let q = self.query.trim().to_ascii_lowercase();
        providers
            .iter()
            .filter(|p| p.enabled)
            .filter_map(|provider| {
                let models: Vec<&PickerModel> = provider
                    .models
                    .iter()
                    .filter(|m| m.matches_modality(modality))
                    .filter(|m| matches_query(provider, m, &q))
                    .collect();
                (!models.is_empty()).then_some(PickerGroup { provider, models })
            })
            .collect()
    }

    /// Filters enabled providers and models strictly by an exact `capability`.
    pub fn groups_for_capability<'a>(
        &self,
        providers: &'a [PickerProvider],
        cap: PickerCapability,
    ) -> Vec<PickerGroup<'a>> {
        let q = self.query.trim().to_ascii_lowercase();
        providers
            .iter()
            .filter(|p| p.enabled)
            .filter_map(|provider| {
                let models: Vec<&PickerModel> = provider
                    .models
                    .iter()
                    .filter(|m| m.supports_capability(cap))
                    .filter(|m| matches_query(provider, m, &q))
                    .collect();
                (!models.is_empty()).then_some(PickerGroup { provider, models })
            })
            .collect()
    }
}

fn matches_query(provider: &PickerProvider, model: &PickerModel, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    model.display_name().to_ascii_lowercase().contains(q)
        || model.id.to_ascii_lowercase().contains(q)
        || provider.name.to_ascii_lowercase().contains(q)
        || provider.driver_label.to_ascii_lowercase().contains(q)
        || model
            .protocol
            .is_some_and(|p| p.label().to_ascii_lowercase().contains(q))
}
