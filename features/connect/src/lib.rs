//! Model directory discovery preview, strict picker filtering, video option
//! cascades, independent audio selection, and pricing quote presentation state.
//!
//! Pure UI state machine: never executes network transport, never touches the
//! filesystem, never stores credentials, and never depends on sibling features.
#![forbid(unsafe_code)]

pub mod directory;
pub mod options;
pub mod picker;

pub use directory::{DirectoryEntry, DirectoryState, DiscoverySource};
pub use options::{AudioSelection, QuoteState, VideoCascade, VideoProfileView, VideoSelection};
pub use paida_kit::chat::ChatProtocol;
pub use picker::{
    PickerCapability, PickerGroup, PickerModality, PickerModel, PickerProvider, PickerSelection,
    PickerState,
};

use paida_kernel::{HostEvent, HostFeedback};

/// Complete feature state owned by the desktop shell adapter.
#[derive(Clone, Debug, Default)]
pub struct ConnectState {
    pub directory: DirectoryState,
    pub picker: PickerState,
    pub quote: QuoteState,
    pub video: VideoSelection,
    pub audio: AudioSelection,
}

/// Incoming events routed through the object-safe [`ConnectHost`] boundary.
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectEvent {
    SetDirectoryQuery(String),
    ToggleDirectoryModality(Option<PickerModality>),
    ToggleDirectoryRow(String),
    SelectAllEligibleDirectory,
    ClearDirectorySelection,
    RequestApplyDirectory,
    ClearDirectory,
    SetPickerQuery(String),
    SelectModel {
        service_id: String,
        model_id: String,
    },
    SetVideoDuration {
        seconds: Option<u32>,
        cascade: VideoCascade,
    },
    SetVideoResolution {
        resolution: Option<String>,
        cascade: VideoCascade,
    },
    SetVideoRatio {
        ratio: Option<String>,
        cascade: VideoCascade,
    },
    SetVideoGenerateAudio(Option<bool>),
    SetAudioSelection(AudioSelection),
    SetQuote(QuoteState),
}

/// Effects emitted by `paida-feature-connect` back to the thin host adapter.
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectEffect {
    ApplyDirectorySelection(Vec<String>),
    ModelSelected {
        service_id: String,
        model_id: String,
    },
    RefreshQuote,
}

/// Object-safe host boundary implemented by the desktop shell adapter.
pub trait ConnectHost: HostFeedback {
    fn connect_state(&self) -> &ConnectState;
    fn connect_state_mut(&mut self) -> &mut ConnectState;
    fn providers(&self) -> &[PickerProvider];
    fn on_connect_effect(&mut self, effect: ConnectEffect);
}

/// Dispatches one event through an object-safe [`ConnectHost`].
pub fn dispatch(host: &mut dyn ConnectHost, event: ConnectEvent) {
    match event {
        ConnectEvent::SetDirectoryQuery(q) => {
            host.connect_state_mut().directory.set_query(q);
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::ToggleDirectoryModality(modality) => {
            host.connect_state_mut().directory.modality_filter = modality;
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::ToggleDirectoryRow(id) => {
            host.connect_state_mut().directory.toggle_selected(&id);
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::SelectAllEligibleDirectory => {
            host.connect_state_mut().directory.select_all_eligible();
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::ClearDirectorySelection => {
            host.connect_state_mut().directory.clear_selection();
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::RequestApplyDirectory => {
            let ids = host.connect_state().directory.selected_ids();
            if !ids.is_empty() {
                host.on_connect_effect(ConnectEffect::ApplyDirectorySelection(ids));
            }
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::ClearDirectory => {
            host.connect_state_mut().directory.clear();
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::SetPickerQuery(q) => {
            host.connect_state_mut().picker.set_query(q);
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::SelectModel {
            service_id,
            model_id,
        } => {
            let valid = host.providers().iter().any(|p| {
                p.enabled && p.id == service_id && p.models.iter().any(|m| m.id == model_id)
            });
            if valid {
                host.connect_state_mut().picker.selection = Some(PickerSelection {
                    service_id: service_id.clone(),
                    model_id: model_id.clone(),
                });
                host.on_connect_effect(ConnectEffect::ModelSelected {
                    service_id,
                    model_id,
                });
                host.on_connect_effect(ConnectEffect::RefreshQuote);
            }
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::SetVideoDuration { seconds, cascade } => {
            host.connect_state_mut()
                .video
                .apply_duration(seconds, &cascade);
            host.on_connect_effect(ConnectEffect::RefreshQuote);
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::SetVideoResolution {
            resolution,
            cascade,
        } => {
            host.connect_state_mut()
                .video
                .apply_resolution(resolution, &cascade);
            host.on_connect_effect(ConnectEffect::RefreshQuote);
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::SetVideoRatio { ratio, cascade } => {
            host.connect_state_mut().video.apply_ratio(ratio, &cascade);
            host.on_connect_effect(ConnectEffect::RefreshQuote);
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::SetVideoGenerateAudio(enabled) => {
            host.connect_state_mut().video.generate_audio = enabled;
            host.on_connect_effect(ConnectEffect::RefreshQuote);
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::SetAudioSelection(audio) => {
            host.connect_state_mut().audio = audio;
            host.on_connect_effect(ConnectEffect::RefreshQuote);
            host.emit(HostEvent::RequestRedraw);
        }
        ConnectEvent::SetQuote(quote) => {
            host.connect_state_mut().quote = quote;
            host.emit(HostEvent::RequestRedraw);
        }
    }
}

#[cfg(test)]
mod tests;
