//! Independent audio workspace feature: real decoded WAV playback,
//! interactive waveform transport, and compact audio generation editor.
//! Communicates with the desktop shell exclusively through an object-safe
//! [`AudioHost`] boundary with zero cross-feature or core/service dependencies.
#![forbid(unsafe_code)]

mod editor;
mod playback;
mod waveform;

pub use editor::{AudioGenDraft, AudioPlanSummary, editor_key, editor_view};
pub use playback::{
    AudioEngine, AudioPlayState, AudioTarget, MAX_AUDIO_FILE_BYTES, format_time_ms, resample_peaks,
};
pub use waveform::{card_view, compact_card_view};

use paida_kernel::HostFeedback;
use rune::Waker;
use std::path::PathBuf;

/// Independent audio creation capabilities matching `paida_core::audio::AudioCapability`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AudioCapabilityKind {
    Speech,
    Music,
    SoundEffect,
}

impl AudioCapabilityKind {
    pub const ALL: [Self; 3] = [Self::Speech, Self::Music, Self::SoundEffect];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Speech => "speech",
            Self::Music => "music",
            Self::SoundEffect => "sound_effect",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Speech => "语音",
            Self::Music => "音乐",
            Self::SoundEffect => "音效",
        }
    }

    pub const fn glyph(self) -> &'static str {
        match self {
            Self::Speech => "microphone",
            Self::Music => "music",
            Self::SoundEffect => "sound",
        }
    }

    pub const fn uses_voice(self) -> bool {
        matches!(self, Self::Speech)
    }

    pub const fn uses_duration(self) -> bool {
        matches!(self, Self::Music | Self::SoundEffect)
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "speech" => Some(Self::Speech),
            "music" => Some(Self::Music),
            "sound_effect" => Some(Self::SoundEffect),
            _ => None,
        }
    }
}

/// Snapshot of a normalized audio asset attached to a canvas node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioAssetView {
    pub id: u64,
    pub duration_ms: u64,
    pub peaks: Vec<u8>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub capability: Option<AudioCapabilityKind>,
    pub file_label: String,
}

/// Visible lifecycle status of an audio node on the canvas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioStatus {
    Empty,
    Importing,
    Generating { count: usize, percent: Option<u8> },
    NeedsReconcile { count: usize },
    Ready,
    Error(String),
}

/// Lightweight node snapshot rendered by the audio card view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioNodeView {
    pub id: u64,
    pub title: String,
    pub prompt: String,
    pub selected: bool,
    pub asset: Option<AudioAssetView>,
    pub status: AudioStatus,
}

/// Compatible audio model metadata exposed by the host catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioCatalogModel {
    pub id: String,
    pub label: String,
    pub capabilities: Vec<AudioCapabilityKind>,
    pub voices: Vec<String>,
    pub durations: Vec<u32>,
}

impl AudioCatalogModel {
    pub fn display_name(&self) -> &str {
        if self.label.trim().is_empty() {
            &self.id
        } else {
            &self.label
        }
    }

    pub fn supports(&self, cap: AudioCapabilityKind) -> bool {
        self.capabilities.contains(&cap)
    }
}

/// Compatible audio service profile exposed by the host catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioCatalogProvider {
    pub id: String,
    pub name: String,
    pub driver_label: String,
    pub models: Vec<AudioCatalogModel>,
}

impl AudioCatalogProvider {
    pub fn models_for(&self, cap: AudioCapabilityKind) -> Vec<&AudioCatalogModel> {
        self.models.iter().filter(|m| m.supports(cap)).collect()
    }

    pub fn supports(&self, cap: AudioCapabilityKind) -> bool {
        self.models.iter().any(|m| m.supports(cap))
    }
}

/// Flat request schema passed to `"audio_plan"` / `"audio_generate"` via the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioRequest {
    pub node_id: u64,
    pub prompt: String,
    pub service: Option<String>,
    pub model: Option<String>,
    pub capability: AudioCapabilityKind,
    pub voice: Option<String>,
    pub seconds: Option<u32>,
    pub request_id: Option<String>,
    pub confirm: bool,
}

/// High-level shell actions emitted by audio card and editor controls.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioAction {
    Select(u64),
    OpenGeneration(u64),
    ImportInto(u64),
    Export(u64),
    CopyPath(u64),
    Reveal(u64),
    OpenSettings,
    OpenReconcile(u64),
    OpenNodeMenu(u64, [f32; 2]),
    CancelGeneration(u64),
}

/// Object-safe host boundary implemented by the desktop shell adapter.
pub trait AudioHost: HostFeedback {
    fn audio_engine(&self) -> &AudioEngine;
    fn audio_engine_mut(&mut self) -> &mut AudioEngine;
    fn audio_draft(&self) -> Option<&AudioGenDraft>;
    fn audio_draft_mut(&mut self) -> Option<&mut AudioGenDraft>;
    fn close_audio_draft(&mut self);
    fn audio_catalog(&self) -> &[AudioCatalogProvider];
    fn resolve_audio_path(&self, node_id: u64, asset_id: u64) -> Option<PathBuf>;
    fn audio_waker(&self) -> Option<Waker>;
    fn next_audio_request_id(&mut self, node_id: u64) -> String;
    fn stop_competing_media(&mut self);
    fn plan_audio(&mut self, request: &AudioRequest) -> Result<AudioPlanSummary, String>;
    fn submit_audio(&mut self, request: &AudioRequest, revision: u64) -> Result<u64, String>;
    fn on_audio_action(&mut self, action: AudioAction);
}

/// Toggle playback for `(node_id, asset_id)` through an object-safe [`AudioHost`].
pub fn toggle_playback(host: &mut dyn AudioHost, node_id: u64, asset_id: u64, duration_ms: u64) {
    let already_playing = host.audio_engine().is_playing_asset(node_id, asset_id);
    if !already_playing {
        host.stop_competing_media();
    }
    let Some(path) = host.resolve_audio_path(node_id, asset_id) else {
        host.audio_engine_mut().record_error(
            node_id,
            asset_id,
            "找不到安全的本地 WAV 音频文件，请重新导入",
        );
        host.emit(paida_kernel::HostEvent::RequestRedraw);
        return;
    };
    let waker = host.audio_waker();
    let target = AudioTarget {
        node_id,
        asset_id,
        path,
    };
    host.audio_engine_mut().toggle(target, duration_ms, waker);
    host.emit(paida_kernel::HostEvent::RequestRedraw);
}

/// Seek playback position by normalized ratio `0.0..=1.0` without re-decoding.
pub fn seek_ratio(
    host: &mut dyn AudioHost,
    node_id: u64,
    asset_id: u64,
    duration_ms: u64,
    ratio: f32,
) {
    let path = host.resolve_audio_path(node_id, asset_id);
    let waker = host.audio_waker();
    if let Some(path) = path {
        let target = AudioTarget {
            node_id,
            asset_id,
            path,
        };
        host.audio_engine_mut()
            .seek_ratio(target, duration_ms, ratio, waker);
    } else {
        host.audio_engine_mut().record_error(
            node_id,
            asset_id,
            "找不到安全的本地 WAV 音频文件，无法定位",
        );
    }
    host.emit(paida_kernel::HostEvent::RequestRedraw);
}

/// Retry loading a previously failed audio file and begin playback.
pub fn retry_playback(host: &mut dyn AudioHost, node_id: u64, asset_id: u64, duration_ms: u64) {
    host.audio_engine_mut().clear_error(node_id, asset_id);
    toggle_playback(host, node_id, asset_id, duration_ms);
}

/// Stop active audio playback immediately (e.g. tab switch, close, video play).
pub fn stop_playback(host: &mut dyn AudioHost) {
    host.audio_engine_mut().stop();
}

/// Poll active playback events and schedule lightweight UI refresh while playing.
pub fn poll_audio(host: &mut dyn AudioHost) -> (bool, bool) {
    host.audio_engine_mut().poll()
}

/// Request a non-network `"audio_plan"` preview through the host.
pub fn request_audio_plan(host: &mut dyn AudioHost) {
    let Some(req) = host.audio_draft().and_then(|d| d.build_request(false)) else {
        if let Some(d) = host.audio_draft_mut() {
            d.error = Some("请先填写描述并确认参数有效".into());
        }
        host.emit(paida_kernel::HostEvent::RequestRedraw);
        return;
    };
    let result = host.plan_audio(&req);
    if let Some(d) = host.audio_draft_mut() {
        match result {
            Ok(summary) => d.apply_plan(summary),
            Err(err) => d.apply_error(err),
        }
    }
    host.emit(paida_kernel::HostEvent::RequestRedraw);
}

/// Explicitly submit `"audio_generate"` with `confirm = true` through the host.
pub fn confirm_audio_generate(host: &mut dyn AudioHost) {
    let (req, revision, node_id) = match host.audio_draft() {
        Some(d) => match d.build_request(true) {
            Some(req) => (req, d.revision, d.node_id),
            None => {
                if let Some(draft) = host.audio_draft_mut() {
                    draft.error = Some("请先选择兼容服务、模型并填写描述".into());
                }
                host.emit(paida_kernel::HostEvent::RequestRedraw);
                return;
            }
        },
        None => return,
    };
    if host.audio_catalog().is_empty() {
        if let Some(draft) = host.audio_draft_mut() {
            draft.error = Some("尚未配置支持独立音频生成的服务".into());
        }
        host.emit(paida_kernel::HostEvent::RequestRedraw);
        return;
    }
    match host.submit_audio(&req, revision) {
        Ok(_task_id) => {
            host.close_audio_draft();
            host.on_audio_action(AudioAction::Select(node_id));
        }
        Err(err) => {
            if let Some(draft) = host.audio_draft_mut() {
                draft.apply_error(err);
            }
        }
    }
    host.emit(paida_kernel::HostEvent::RequestRedraw);
}

/// Refresh client `request_id` after explicit parameter changes or retry.
pub fn refresh_request_id(host: &mut dyn AudioHost) {
    let Some(node_id) = host.audio_draft().map(|d| d.node_id) else {
        return;
    };
    let next_id = host.next_audio_request_id(node_id);
    if let Some(draft) = host.audio_draft_mut() {
        draft.request_id = next_id;
    }
}
