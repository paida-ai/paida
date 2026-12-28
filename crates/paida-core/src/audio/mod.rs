//! Standalone audio assets, safe FFmpeg/FFprobe normalization, waveform peaks,
//! and undoable Session publishing helpers.
use crate::{
    Session,
    canvas::{Id, Kind},
    project::{MEDIA, uid},
    session::Change,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Duration,
};

pub(crate) mod ambience;
pub(crate) mod dialogue_render;
mod jobs;
mod normalize;
pub use dialogue_render::DialoguePrepareAudio;
pub(crate) use dialogue_render::DialogueAudioResult;
pub use jobs::AudioOptions;
pub(crate) use jobs::{AudioBinding, AudioOutcome, finalize_audio_bytes};
pub(crate) use normalize::open_normalized_wav;
pub use normalize::{normalize_audio_bytes, normalize_audio_file};

pub const AUDIO_EXTENSIONS: [&str; 6] = ["wav", "mp3", "m4a", "ogg", "flac", "aac"];
pub const MAX_AUDIO_INPUT_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_AUDIO_GENERATED_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_AUDIO_DURATION_MS: u64 = 10 * 60 * 1000;
pub const MAX_AUDIO_PEAKS: usize = 256;
pub const DEFAULT_PEAK_BINS: usize = 128;
pub const NORMALIZED_SAMPLE_RATE: u32 = 44_100;
pub const MAX_AUDIO_RUNTIME: Duration = Duration::from_secs(30);
pub const MAX_AUDIO_PROMPT_LEN: usize = 32_768;
const MAX_AUDIO_REFERENCES: usize = 64;
const MIN_SAMPLE_RATE: u32 = 8_000;
const MAX_SAMPLE_RATE: u32 = 192_000;

/// Distinct audio creation capabilities sharing `Kind::Audio`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, Ord, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AudioCapability {
    Speech,
    Music,
    SoundEffect,
}

impl AudioCapability {
    pub const ALL: [Self; 3] = [Self::Speech, Self::Music, Self::SoundEffect];

    pub fn label(self) -> &'static str {
        match self {
            Self::Speech => "语音",
            Self::Music => "音乐",
            Self::SoundEffect => "音效",
        }
    }

    pub fn default_title(self) -> &'static str {
        match self {
            Self::Speech => "语音结果",
            Self::Music => "音乐结果",
            Self::SoundEffect => "音效结果",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Speech => "speech",
            Self::Music => "music",
            Self::SoundEffect => "sound_effect",
        }
    }

    pub fn to_generation(self) -> crate::generation::Capability {
        match self {
            Self::Speech => crate::generation::Capability::Speech,
            Self::Music => crate::generation::Capability::Music,
            Self::SoundEffect => crate::generation::Capability::SoundEffect,
        }
    }

    pub fn from_generation(cap: crate::generation::Capability) -> Option<Self> {
        match cap {
            crate::generation::Capability::Speech => Some(Self::Speech),
            crate::generation::Capability::Music => Some(Self::Music),
            crate::generation::Capability::SoundEffect => Some(Self::SoundEffect),
            _ => None,
        }
    }
}

/// Safe provenance metadata for generated audio (never stores URLs, secrets, or host paths).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioOrigin {
    pub service_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub capability: AudioCapability,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u32>,
}

impl AudioOrigin {
    pub fn valid(&self) -> bool {
        let valid_text = |s: &str, max: usize| {
            !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
        };
        valid_text(&self.service_id, 128)
            && self.model.as_deref().is_none_or(|m| valid_text(m, 256))
            && self.references.len() <= MAX_AUDIO_REFERENCES
    }
}

/// Portable normalized PCM-16 `.wav` audio asset attached to a `Kind::Audio` node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioAsset {
    pub id: u64,
    #[serde(with = "crate::project::paths")]
    pub file: PathBuf,
    pub duration_ms: u64,
    pub peaks: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability: Option<AudioCapability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<AudioOrigin>,
}

impl AudioAsset {
    pub fn new(id: u64, file: PathBuf, duration_ms: u64, peaks: Vec<u8>) -> Self {
        Self {
            id,
            file,
            duration_ms,
            peaks,
            sample_rate: None,
            channels: None,
            capability: None,
            prompt: None,
            generation: None,
        }
    }

    pub fn valid(&self) -> bool {
        self.id != 0
            && is_safe_audio_path(&self.file)
            && (1..=MAX_AUDIO_DURATION_MS).contains(&self.duration_ms)
            && (1..=MAX_AUDIO_PEAKS).contains(&self.peaks.len())
            && self
                .sample_rate
                .is_none_or(|r| (MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&r))
            && self.channels.is_none_or(|c| matches!(c, 1 | 2))
            && self
                .prompt
                .as_deref()
                .is_none_or(|p| p.len() <= MAX_AUDIO_PROMPT_LEN)
            && self.generation.as_ref().is_none_or(AudioOrigin::valid)
            && match (&self.capability, &self.generation) {
                (Some(cap), Some(origin)) => *cap == origin.capability,
                _ => true,
            }
    }
}

/// Optional metadata attached when publishing approved generated audio bytes.
#[derive(Clone, Debug, Default)]
pub struct AudioMetadata {
    pub capability: Option<AudioCapability>,
    pub prompt: Option<String>,
    pub generation: Option<AudioOrigin>,
}

impl AudioMetadata {
    pub fn validate(&self) -> Result<(), String> {
        if self
            .prompt
            .as_deref()
            .is_some_and(|p| p.len() > MAX_AUDIO_PROMPT_LEN)
        {
            return Err("音频描述超过长度限制".into());
        }
        if self.generation.as_ref().is_some_and(|g| !g.valid()) {
            return Err("音频生成来源元数据无效".into());
        }
        if let (Some(cap), Some(origin)) = (&self.capability, &self.generation)
            && *cap != origin.capability
        {
            return Err("音频能力标记与来源记录不一致".into());
        }
        Ok(())
    }
}

/// Result returned after publishing an audio asset or normalized bytes onto the board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioPublishResult {
    pub node_id: Id,
    pub asset_id: u64,
    /// True when a new independent node was created next to the source node to avoid overwriting.
    pub created_node: bool,
}

pub fn is_audio_extension(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    AUDIO_EXTENSIONS.contains(&lower.as_str())
}

/// Strictly validates a portable project-relative `.wav` asset path inside `MEDIA` or `samples`.
pub fn is_safe_audio_path(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }
    let Some(raw) = path.to_str() else {
        return false;
    };
    // Path::join adds native separators on Windows, even when the parent
    // already uses '/'. Check the components below for parent/root/prefix.
    // A backslash in a Unix filename would change meaning upon serialization.
    if raw
        .chars()
        .any(|c| c.is_control() || c == ':' || (!cfg!(windows) && c == '\\'))
    {
        return false;
    }
    if !path.components().all(|c| match c {
        Component::Normal(part) => part.to_str().is_some_and(|s| !s.starts_with('.')),
        _ => false,
    }) {
        return false;
    }
    if !(path.starts_with(MEDIA) || path.starts_with("samples")) {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

pub(crate) fn existing_regular_file(root: &Path, relative: &Path) -> bool {
    let Ok(canon_root) = root.canonicalize() else {
        return false;
    };
    let mut current = root.to_path_buf();
    for component in relative {
        current.push(component);
        let Ok(meta) = current.symlink_metadata() else {
            return false;
        };
        if meta.is_symlink() {
            return false;
        }
    }
    current.is_file()
        && current
            .canonicalize()
            .is_ok_and(|p| p.starts_with(&canon_root))
}

/// Deletes a staged `.wav` file inside `root` only if it is a safe non-symlink audio asset path.
pub fn cleanup_audio_asset(root: &Path, asset: &AudioAsset) {
    if !is_safe_audio_path(&asset.file) {
        return;
    }
    let path = root.join(&asset.file);
    if path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && !m.is_symlink())
    {
        let _ = fs::remove_file(path);
    }
}

impl Session {
    /// Returns linked upstream node IDs that currently hold an audio asset.
    pub fn linked_audio(&self, id: Id) -> Vec<Id> {
        self.board
            .inputs(id)
            .into_iter()
            .filter(|n| self.board.get(*n).is_some_and(|item| item.audio.is_some()))
            .collect()
    }

    /// Publishes an already normalized `AudioAsset` residing in `<self.root>` via an undoable
    /// transaction.
    ///
    /// - If `target` is `Some(id)`, `!attach_as_new`, and `id` is an empty `Kind::Audio` node,
    ///   the asset populates that node.
    /// - If `target` is `Some(id)` and the node already has audio, is non-audio, or
    ///   `attach_as_new` is true, an independent linked `Kind::Audio` node is created beside it
    ///   so existing assets are never overwritten.
    /// - If `target` is `None`, a centered standalone `Kind::Audio` node is created.
    ///
    /// On `Err`, no board edit is committed. Callers that staged `asset.file` should call
    /// `cleanup_audio_asset(&self.root, &asset)` if publishing fails.
    pub fn publish_audio_asset(
        &mut self,
        target: Option<Id>,
        asset: AudioAsset,
        references: &[Id],
        attach_as_new: bool,
    ) -> Result<AudioPublishResult, String> {
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        if !asset.valid() {
            return Err("音频资产元数据无效".into());
        }
        if !existing_regular_file(&self.root, &asset.file) {
            return Err("音频文件缺失或路径非法".into());
        }
        if self
            .board
            .stored_nodes()
            .any(|n| n.audio.as_ref().is_some_and(|a| a.id == asset.id))
        {
            return Err("音频资产编号已存在".into());
        }
        if references.len() > 32 {
            return Err("单次最多连接 32 个参考节点".into());
        }
        let mut dedup_refs = Vec::with_capacity(references.len());
        let mut seen = BTreeSet::new();
        for &ref_id in references {
            self.node(ref_id)?;
            if seen.insert(ref_id) {
                dedup_refs.push(ref_id);
            }
        }
        if let Some(id) = target {
            self.node(id)?;
        }

        let asset_id = asset.id;
        let fill_existing = target.is_some_and(|id| {
            !attach_as_new
                && self
                    .board
                    .get(id)
                    .is_some_and(|n| n.kind == Kind::Audio && n.audio.is_none())
        });

        self.transaction(|s| match target {
            Some(id) if fill_existing => {
                let before = s.node(id)?.clone();
                let mut next = before.clone();
                if next.prompt.is_empty()
                    && let Some(prompt) = asset.prompt.clone()
                {
                    next.prompt = prompt;
                }
                next.audio = Some(asset);
                s.board.put(next);
                s.record(Change::Replace(Box::new(before)));
                for ref_id in dedup_refs {
                    if ref_id != id && !s.board.has_link(ref_id, id) {
                        s.link(ref_id, id, true)?;
                    }
                }
                Ok(AudioPublishResult {
                    node_id: id,
                    asset_id,
                    created_node: false,
                })
            }
            Some(source) => {
                let pos = s.beside(source, Kind::Audio.default_size())?;
                let title = asset
                    .capability
                    .map_or("音频结果", AudioCapability::default_title);
                let new_id = s.board.add(Kind::Audio, pos, title);
                let mut next = s.node(new_id)?.clone();
                if let Some(prompt) = asset.prompt.clone() {
                    next.prompt = prompt;
                }
                next.audio = Some(asset);
                s.board.put(next);
                s.board.connect(source, new_id);
                for ref_id in dedup_refs {
                    if ref_id != source && ref_id != new_id && !s.board.has_link(ref_id, new_id) {
                        s.board.connect(ref_id, new_id);
                    }
                }
                s.record(Change::Remove(vec![new_id]));
                if s.selected.as_slice() == [source] {
                    s.selected = vec![new_id];
                }
                Ok(AudioPublishResult {
                    node_id: new_id,
                    asset_id,
                    created_node: true,
                })
            }
            None => {
                let center = s.board.view.world(s.viewport.center());
                let name = asset.capability.map_or("音频", AudioCapability::label);
                let (pos, title) = s.centered_placement(Kind::Audio, center, name);
                let prompt = asset.prompt.as_deref().unwrap_or("").to_owned();
                let new_id = s.create(Kind::Audio, pos, &title, &prompt)?;
                s.board.nodes.get_mut(&new_id).unwrap().audio = Some(asset);
                for ref_id in dedup_refs {
                    if ref_id != new_id && !s.board.has_link(ref_id, new_id) {
                        s.link(ref_id, new_id, true)?;
                    }
                }
                Ok(AudioPublishResult {
                    node_id: new_id,
                    asset_id,
                    created_node: true,
                })
            }
        })
    }

    /// Normalizes approved raw audio bytes and publishes them via undoable graph edits.
    /// Guarantees no stale files and no board modifications if normalization or publishing fails.
    #[allow(clippy::too_many_arguments)]
    pub fn publish_generated_audio_bytes(
        &mut self,
        target: Option<Id>,
        extension: &str,
        bytes: &[u8],
        metadata: AudioMetadata,
        references: &[Id],
        attach_as_new: bool,
        stop: &AtomicBool,
    ) -> Result<AudioPublishResult, String> {
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        metadata.validate()?;
        if references.len() > 32 {
            return Err("单次最多连接 32 个参考节点".into());
        }
        for &ref_id in references {
            self.node(ref_id)?;
        }
        if let Some(id) = target {
            self.node(id)?;
        }
        let mut asset = normalize_audio_bytes(&self.root, extension, bytes, uid(), stop)?;
        asset.capability = metadata
            .capability
            .or_else(|| metadata.generation.as_ref().map(|g| g.capability));
        asset.prompt = metadata.prompt;
        asset.generation = metadata.generation;
        match self.publish_audio_asset(target, asset.clone(), references, attach_as_new) {
            Ok(result) => Ok(result),
            Err(err) => {
                cleanup_audio_asset(&self.root, &asset);
                Err(err)
            }
        }
    }
}
