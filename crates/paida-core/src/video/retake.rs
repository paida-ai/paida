//! Replace just a chosen frame range of a materialized take. Never mutate a
//! file, change playback selection, consult a proxy, or submit generation.
mod files;
mod probe;
mod render;
mod splice;

use super::Clip;
use crate::{
    Session,
    canvas::{Id, Kind},
    generation::sha256_hex,
    jobs::{Destination, ResultMedia},
    media::{self, PendingVideo},
    project::{MEDIA, uid},
    session::{Change, Result},
};
use files::{Frozen, check};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const MAX_FRAMES: u32 = 900;
const LABEL: &str = "局部重拍 · ";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RetakeFit {
    /// Keep every frame in the selected insert. Both ranges and both frame rates must match.
    #[default]
    Exact,
    /// Redistribute the selected insert over the cut, retaining its first and last frames.
    Stretch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RetakeAudioMode {
    /// Preserve the original AAC soundtrack bit-for-bit untouched (default).
    #[default]
    KeepOriginal,
    /// Replace `[start, end)` audio with the patch clip's audio at 48 kHz while
    /// preserving original samples outside `[start, end)` bit-for-bit before AAC encode.
    ReplaceWindowFromPatch,
}

impl RetakeAudioMode {
    pub fn is_default(&self) -> bool {
        matches!(self, Self::KeepOriginal)
    }
}

/// Bind independently previewed candidates to their actual media, not the playback proxy.
#[derive(Clone, PartialEq, Eq)]
pub struct RetakeSource {
    pub fps: u32,
    pub frames: u32,
    pub has_audio: bool,
    take_id: Id,
    duration_bits: u64,
    digest: String,
    // Private decoded track information is produced only by the local probe.
    // Neither project data nor a service request may supply this cache.
    verified: probe::Video,
}

impl std::fmt::Debug for RetakeSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RetakeSource")
            .field("fps", &self.fps)
            .field("frames", &self.frames)
            .field("has_audio", &self.has_audio)
            .finish_non_exhaustive()
    }
}

impl RetakeSource {
    pub fn fingerprint(&self) -> &str {
        &self.digest
    }

    pub(crate) fn check_bytes(&self, clip: &Clip, bytes: &[u8]) -> Result<()> {
        self.check_digest(clip, &sha256_hex(bytes))
    }

    fn check_digest(&self, clip: &Clip, digest: &str) -> Result<()> {
        if clip.id != self.take_id
            || clip.duration.to_bits() != self.duration_bits
            || digest != self.digest
            || self.fps != self.verified.fps
            || self.frames != self.verified.frames
            || self.has_audio != self.verified.has_audio
        {
            return Err("视频在核对后已改变，请重新选择候选".into());
        }
        self.verified.matches_clip(clip)
    }
}

/// Blocking frame check for a desktop worker. Only a validated original
/// asset in this project is considered. No lookup by free-form filename.
pub fn probe_retake_source(root: &Path, clip: &Clip, stop: &AtomicBool) -> Result<RetakeSource> {
    probe_retake_cached(root, clip, stop, None)
}

/// A cache hit still reads the original bytes and checks the private track
/// snapshot. A stale or modified hint never replaces local media validation.
pub fn probe_retake_cached(
    root: &Path,
    clip: &Clip,
    stop: &AtomicBool,
    prior: Option<&RetakeSource>,
) -> Result<RetakeSource> {
    check(stop)?;
    media::check_helpers()?;
    let digest = sha256_hex(&files::read_clip(root, clip)?);
    check(stop)?;
    if let Some(prior) = prior
        && prior.check_digest(clip, &digest).is_ok()
    {
        return Ok(prior.clone());
    }
    let path = files::asset_path(root, clip)?;
    let info = probe::inspect(&path, stop)?;
    info.matches_clip(clip)?;
    let source = info.bind(clip, digest);
    check(stop)?;
    source.check_bytes(clip, &files::read_clip(root, clip)?)?;
    check(stop)?;
    Ok(source)
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Retake {
    pub node_id: Id,
    /// Explicit base take. Selection remains unchanged until the user chooses a result.
    pub take_id: Id,
    pub patch_node_id: Id,
    pub patch_take_id: Id,
    /// Original start frame, zero-based and inclusive.
    pub start: u32,
    /// Original end frame, exclusive.
    pub end: u32,
    /// Replacement start frame, zero-based and inclusive.
    pub patch_start: u32,
    /// Replacement end frame, exclusive. The replacement audio is never mixed in.
    pub patch_end: u32,
    /// Destination frame rate, matching the original CFR recording.
    pub fps: u32,
    #[serde(default)]
    pub fit: RetakeFit,
    #[serde(default)]
    pub audio_mode: RetakeAudioMode,
    #[serde(skip)]
    #[schemars(skip)]
    pub source: Option<RetakeSource>,
    #[serde(skip)]
    #[schemars(skip)]
    pub patch: Option<RetakeSource>,
}

impl Retake {
    pub fn validate(&self) -> Result<u32> {
        if [
            self.node_id,
            self.take_id,
            self.patch_node_id,
            self.patch_take_id,
        ]
        .contains(&0)
        {
            return Err("请明确选择原片和补拍候选".into());
        }
        if self.node_id == self.patch_node_id && self.take_id == self.patch_take_id {
            return Err("补拍素材不能是同一条原片".into());
        }
        if !(12..=60).contains(&self.fps) {
            return Err("原片需采用 12 至 60 的整数帧率".into());
        }
        if self.start >= self.end
            || self.end > MAX_FRAMES
            || self.patch_start >= self.patch_end
            || self.patch_end > MAX_FRAMES
        {
            return Err("请选择有效的起止帧，结束帧不计入区间".into());
        }
        let len = self.end - self.start;
        let source_len = self.patch_end - self.patch_start;
        match self.fit {
            RetakeFit::Exact if len != source_len => {
                return Err("逐帧替换需选择相同帧数，或改用适配时长".into());
            }
            RetakeFit::Stretch if len < 2 || source_len < 2 => {
                return Err("适配时长时两段均需至少两帧".into());
            }
            _ => {}
        }
        if let Some(s) = &self.source
            && (s.take_id != self.take_id || s.fps != self.fps || self.end > s.frames)
        {
            return Err("原片与所选的候选、帧率或区间不符".into());
        }
        if let Some(p) = &self.patch {
            if self.patch_take_id != p.take_id || self.patch_end > p.frames {
                return Err("补拍候选与所选区间不符".into());
            }
            if self.fit == RetakeFit::Exact && self.fps != p.fps {
                return Err("逐帧替换需帧率一致，或改用适配时长".into());
            }
            if self.audio_mode == RetakeAudioMode::ReplaceWindowFromPatch && !p.has_audio {
                return Err("补拍素材缺少音轨，无法替换区间音频，请改用保留原片音轨".into());
            }
        }
        Ok(len)
    }
}

/// An immutable edit record, not a generation request. Source binding hashes
/// stay local and are not exposed as caller-supplied arguments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetakeRecord {
    pub source_take_id: Id,
    pub patch_node_id: Id,
    pub patch_take_id: Id,
    pub start: u32,
    pub end: u32,
    pub patch_start: u32,
    pub patch_end: u32,
    pub fps: u32,
    pub source_frames: u32,
    pub patch_frames: u32,
    pub patch_fps: u32,
    pub fit: RetakeFit,
    pub copied_surroundings: bool,
    pub kept_audio: bool,
    #[serde(default, skip_serializing_if = "RetakeAudioMode::is_default")]
    pub audio_mode: RetakeAudioMode,
    source_sha256: String,
    patch_sha256: String,
}

impl RetakeRecord {
    /// Validate untrusted project data before using it for seeks or labels.
    pub fn valid(&self) -> bool {
        let digest = |hash: &str| hash.len() == 64 && hash.bytes().all(|v| v.is_ascii_hexdigit());
        self.source_take_id != 0
            && self.patch_take_id != 0
            && self.patch_node_id != 0
            && digest(&self.source_sha256)
            && digest(&self.patch_sha256)
            && (12..=60).contains(&self.fps)
            && (12..=60).contains(&self.patch_fps)
            && (2..=MAX_FRAMES).contains(&self.source_frames)
            && (2..=MAX_FRAMES).contains(&self.patch_frames)
            && self.start < self.end
            && self.end <= self.source_frames
            && self.patch_start < self.patch_end
            && self.patch_end <= self.patch_frames
            && match self.fit {
                RetakeFit::Exact => {
                    self.fps == self.patch_fps
                        && self.end - self.start == self.patch_end - self.patch_start
                }
                RetakeFit::Stretch => {
                    self.end - self.start >= 2 && self.patch_end - self.patch_start >= 2
                }
            }
    }

    pub fn matches(&self, source: &RetakeSource) -> bool {
        self.valid()
            && self.source_take_id == source.take_id
            && self.source_sha256 == source.digest
            && self.fps == source.fps
            && self.source_frames == source.frames
            && (self.audio_mode != RetakeAudioMode::KeepOriginal
                || self.kept_audio == source.has_audio)
    }

    pub fn matches_patch(&self, patch: &RetakeSource) -> bool {
        self.valid()
            && self.patch_take_id == patch.take_id
            && self.patch_sha256 == patch.digest
            && self.patch_fps == patch.fps
            && self.patch_frames == patch.frames
    }
}

impl Clip {
    pub fn is_local_retake(&self) -> bool {
        self.generation.is_none()
            && self.recut.is_none()
            && self.dialogue_mix.is_none()
            && self.file.parent() == Some(Path::new(MEDIA))
            && self.file.extension().is_some_and(|v| v == "mp4")
            && self
                .file
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|v| v.strip_prefix("retake-"))
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
            && self.prompt.as_deref().is_some_and(|v| v.starts_with(LABEL))
            && self
                .retake
                .as_deref()
                .is_some_and(|v| v.source_take_id != self.id && v.valid())
    }
}

pub(crate) struct RetakeResult {
    recipe: Retake,
    original: Clip,
    insert: Clip,
    clip: Clip,
    pending: PendingVideo,
    output_hash: String,
}

impl Session {
    pub fn video_retake(&mut self, recipe: Retake) -> Result<Id> {
        recipe.validate()?;
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        media::check_helpers()?;
        self.jobs.admission(recipe.node_id)?;
        let original = self.retake_clip(recipe.node_id, recipe.take_id)?.clone();
        let insert = self
            .retake_clip(recipe.patch_node_id, recipe.patch_take_id)?
            .clone();
        if original.file == insert.file {
            return Err("请选择与原片不同的补拍素材".into());
        }
        let base = Frozen::new(&self.root, original, recipe.source.as_ref())?;
        let patch = Frozen::new(&self.root, insert, recipe.patch.as_ref())?;
        let root = self.root.clone();
        let id = uid();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        self.jobs.note(match recipe.audio_mode {
            RetakeAudioMode::KeepOriginal => "正在合成补拍画面，保留原片声音与时长…",
            RetakeAudioMode::ReplaceWindowFromPatch => "正在合成补拍画面并替换区间对白音轨…",
        });
        self.jobs.start(
            id,
            stop,
            Destination::Retake(recipe.node_id),
            self.wake.clone(),
            move || assemble(root, recipe, base, patch, &worker),
        );
        Ok(id)
    }

    fn retake_clip(&self, node_id: Id, take_id: Id) -> Result<&Clip> {
        let n = self.node(node_id)?;
        if n.kind != Kind::Video || n.roll.main().is_none() {
            return Err("局部重拍需要已有主片的视频节点".into());
        }
        n.roll
            .clip(take_id)
            .ok_or_else(|| "未找到指定的视频候选".into())
    }

    pub(crate) fn publish_retake(
        &mut self,
        result: RetakeResult,
    ) -> Result<(Id, Option<Id>, &'static str)> {
        let recipe = &result.recipe;
        for (id, clip, source) in [
            (recipe.node_id, &result.original, recipe.source.as_ref()),
            (recipe.patch_node_id, &result.insert, recipe.patch.as_ref()),
        ] {
            if self.retake_clip(id, clip.id)? != clip {
                return Err("素材或候选已改变，未添加局部重拍".into());
            }
            source
                .ok_or("缺少素材核验信息")?
                .check_bytes(clip, &files::read_clip(&self.root, clip)?)?;
        }
        if sha256_hex(&files::read_clip(&self.root, &result.clip)?) != result.output_hash {
            return Err("合成文件已改变，未添加局部重拍".into());
        }
        let before = self.node(recipe.node_id)?.clone();
        let take = result.clip.id;
        let rel = result.clip.file.clone();
        if !self.board.receive(recipe.node_id, result.clip) {
            return Err("未能将局部重拍加入原节点".into());
        }
        self.record(Change::Replace(Box::new(before)));
        result.pending.attached.store(true, Ordering::Release);
        self.jobs.ready_posters.push(rel);
        Ok((
            recipe.node_id,
            Some(take),
            match recipe.audio_mode {
                RetakeAudioMode::KeepOriginal => "已添加局部重拍候选，主片和声音不变",
                RetakeAudioMode::ReplaceWindowFromPatch => {
                    "已添加区间替音补拍候选，区间外原声与主片不变"
                }
            },
        ))
    }
}

/// Reuse the editor's frame-by-frame verification only for the very same
/// candidate bytes. Unbound requests (including MCP) probe the frozen copy.
fn verified_track(
    snapshot: Option<&RetakeSource>,
    clip: &Clip,
    file: &files::Temp,
    digest: &str,
    stop: &AtomicBool,
) -> Result<probe::Video> {
    check(stop)?;
    if let Some(snapshot) = snapshot {
        snapshot.check_digest(clip, digest)?;
        return Ok(snapshot.verified.clone());
    }
    let track = probe::inspect(&file.path()?, stop)?;
    track.matches_clip(clip)?;
    Ok(track)
}

fn assemble(
    root: std::path::PathBuf,
    mut recipe: Retake,
    base: Frozen,
    patch: Frozen,
    stop: &AtomicBool,
) -> Result<ResultMedia> {
    let dir = files::Scratch::new(&root)?;
    let (original, input, base_digest) = base.materialize(&dir, stop)?;
    let (insert, source, patch_digest) = patch.materialize(&dir, stop)?;
    let full = verified_track(
        recipe.source.as_ref(),
        &original,
        &input,
        &base_digest,
        stop,
    )?;
    let detail = verified_track(recipe.patch.as_ref(), &insert, &source, &patch_digest, stop)?;
    recipe.source = Some(full.bind(&original, base_digest.clone()));
    recipe.patch = Some(detail.bind(&insert, patch_digest.clone()));
    recipe.validate()?;
    let (output, copied) = render::replace(&dir, &input, &source, &recipe, &full, &detail, stop)?;
    check(stop)?;
    input.check_hash(&base_digest)?;
    source.check_hash(&patch_digest)?;
    let (pending, output_hash) = output.commit(stop)?;
    check(stop)?;
    let mut clip = media::inspect_video(&root, pending.rel.clone(), uid())?;
    check(stop)?;
    let kept_audio = recipe.audio_mode == RetakeAudioMode::KeepOriginal && full.has_audio;
    let audio = match recipe.audio_mode {
        RetakeAudioMode::KeepOriginal if kept_audio => "沿用原声",
        RetakeAudioMode::KeepOriginal => "原片无声",
        RetakeAudioMode::ReplaceWindowFromPatch => "区间替音",
    };
    clip.prompt = Some(format!(
        "{LABEL}{}–{} 帧 · {audio}",
        recipe.start,
        recipe.end - 1
    ));
    clip.retake = Some(Box::new(RetakeRecord {
        source_take_id: original.id,
        patch_node_id: recipe.patch_node_id,
        patch_take_id: insert.id,
        fps: recipe.fps,
        start: recipe.start,
        end: recipe.end,
        patch_start: recipe.patch_start,
        patch_end: recipe.patch_end,
        fit: recipe.fit,
        source_frames: full.frames,
        patch_frames: detail.frames,
        patch_fps: detail.fps,
        source_sha256: base_digest,
        patch_sha256: patch_digest,
        copied_surroundings: copied,
        kept_audio,
        audio_mode: recipe.audio_mode,
    }));
    Ok(ResultMedia::Retake(Box::new(RetakeResult {
        recipe,
        original,
        insert,
        clip,
        pending,
        output_hash,
    })))
}
