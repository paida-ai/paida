//! Create a normal video draft from bounded, local reference frames. No
//! provider receives anything until an explicit video_generate operation.
use crate::{
    Session,
    audio::{
        AudioAsset, cleanup_audio_asset,
        dialogue_render::{
            FrozenAudioCheck, FrozenDialogueLine, MIN_PREPARE_DURATION_MS, freeze_single_audio,
            render_aligned_dialogue_wav, slice_frozen_line,
        },
    },
    canvas::{Id, Kind},
    continuity::{ContinuityTrace, MAX_SAFE_ID},
    dialogue::DialogueDelivery,
    generation::{AnchorStrength, PerformanceMode},
    jobs::{Destination, ResultMedia},
    project::uid,
    render::{ShotSettings, VideoMode},
    session::Result,
    stage::check_safe_existing_file,
    video::{Clip, RetakeSource, probe_retake_cached},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

mod frames;
use frames::{Frame, read_asset};

/// Stored on the child, independent of changes to its ordinary generation draft.
/// The node and take identify the exact edit destination, even after another
/// candidate was selected there. This never authorizes automatic adoption.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetakeLink {
    pub node_id: Id,
    pub take_id: Id,
    pub start: u32,
    pub end: u32,
    pub fps: u32,
    pub first_frame: u32,
    pub last_frame: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogue_line_id: Option<Id>,
    digest: String,
}
impl RetakeLink {
    pub fn matches(&self, source: &RetakeSource) -> bool {
        self.fps == source.fps
            && self.digest == source.fingerprint()
            && self.end <= source.frames
            && self.end.saturating_sub(self.start) >= 2
    }
}

fn inherit_continuity_default() -> bool {
    true
}

/// Positions are presentation frame indices, independent of the active player.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrepareRetake {
    pub node_id: Id,
    pub take_id: Id,
    /// Zero-based first frame to replace.
    pub start: u32,
    /// End of the replacement range, exclusive.
    pub end: u32,
    pub fps: u32,
    /// Source frame to use as the opening or the first picture reference.
    pub first_frame: u32,
    /// Optional second image. Supplying the first frame only is valid.
    pub last_frame: Option<u32>,
    /// Treat the extracted images as content references instead of anchors.
    #[serde(default)]
    pub reference: bool,
    /// Use `VideoMode::Reference` with extracted start/end frames as anchors
    /// so a continuity lock pack can be combined with opening/closing frames.
    #[serde(default)]
    pub anchored_reference: bool,
    /// Inherit the master's continuity pack, shot scale, and negative prompt (default true).
    #[serde(default = "inherit_continuity_default")]
    pub inherit_continuity: bool,
    /// Explicit continuity pack override for the retake draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuity_pack_id: Option<Id>,
    /// Optional anchor adherence override (`strict` / `balanced` / `loose`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_strength: Option<AnchorStrength>,
    /// Anti-onscreen-text toggle override (`None` defaults to `Some(true)` on retakes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_onscreen_text: Option<bool>,
    /// Optional dialogue line ID from the master node's `DialogueTrack` to anchor this retake.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogue_line_id: Option<Id>,
    /// When true, slice & align a window dialogue WAV and enable lip-sync generation.
    #[serde(default)]
    pub lip_sync: bool,
    /// Optional explicit audio node override when `lip_sync` is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lip_sync_audio_node_id: Option<Id>,
    /// Optional performance mode override for the retake draft.
    #[serde(default, skip_serializing_if = "crate::dialogue::is_default_performance_mode")]
    pub performance_mode: Option<PerformanceMode>,
    /// A plain editable description. This operation sends no generation request.
    #[serde(default)]
    pub prompt: String,
    /// Native editor binds its preflight. MCP never supplies a fingerprint or path.
    #[serde(skip)]
    #[schemars(skip)]
    pub source: Option<RetakeSource>,
}

impl PrepareRetake {
    fn validate(&self) -> Result<()> {
        if !(12..=60).contains(&self.fps)
            || self.end.saturating_sub(self.start) < 2
            || self.end > 900
            || self.first_frame >= 900
            || self
                .last_frame
                .is_some_and(|last| last >= 900 || last <= self.first_frame)
        {
            return Err("请检查原片帧率、补拍区间及首尾参考顺序".into());
        }
        if self.reference && self.anchored_reference {
            return Err("reference 与 anchored_reference 不能同时开启".into());
        }
        if self
            .continuity_pack_id
            .is_some_and(|id| id == 0 || id > MAX_SAFE_ID)
        {
            return Err("一致性锁定包编号无效".into());
        }
        if self
            .dialogue_line_id
            .is_some_and(|id| id == 0 || id > MAX_SAFE_ID)
        {
            return Err("对白句编号无效".into());
        }
        if self
            .lip_sync_audio_node_id
            .is_some_and(|id| id == 0 || id > MAX_SAFE_ID)
        {
            return Err("口型补拍音频节点编号无效".into());
        }
        if self.lip_sync {
            if !matches!(
                self.performance_mode,
                None | Some(PerformanceMode::LipSync | PerformanceMode::VoiceGuide)
            ) {
                return Err("开启口型驱动补拍时，表演模式仅支持省略、口型同步或音色引导".into());
            }
            if self.dialogue_line_id.is_none() && self.lip_sync_audio_node_id.is_none() {
                return Err(
                    "开启口型驱动补拍时，请指定 dialogue_line_id 或 lip_sync_audio_node_id".into(),
                );
            }
        } else {
            if self.lip_sync_audio_node_id.is_some() {
                return Err("未开启口型驱动补拍时不能指定 lip_sync_audio_node_id".into());
            }
            if matches!(
                self.performance_mode,
                Some(PerformanceMode::LipSync | PerformanceMode::VoiceGuide)
            ) {
                return Err("未开启口型驱动补拍时不能设为口型同步或音色引导模式".into());
            }
        }
        if self.prompt.len() > 32_768 || self.prompt.contains('\0') {
            return Err("请缩短补拍提示词或移除无效字符".into());
        }
        Ok(())
    }

    fn draft(
        &self,
        frames: &[Id],
        audio_id: Option<Id>,
        defaults: Option<&ShotSettings>,
        master_continuity: Option<&ContinuityTrace>,
    ) -> ShotSettings {
        let mode = if self.lip_sync || self.reference || self.anchored_reference {
            VideoMode::Reference
        } else {
            VideoMode::FirstLastFrame
        };
        let continuity_pack_id = self.continuity_pack_id.or_else(|| {
            self.inherit_continuity
                .then(|| {
                    defaults
                        .and_then(|s| s.continuity_pack_id)
                        .or_else(|| master_continuity.and_then(|c| c.pack_id))
                })
                .flatten()
        });
        let anchor_strength = self.anchor_strength.or_else(|| {
            self.inherit_continuity
                .then(|| {
                    defaults
                        .and_then(|s| s.anchor_strength)
                        .or_else(|| master_continuity.and_then(|c| c.anchor_strength))
                })
                .flatten()
        });
        let negative_prompt = self
            .inherit_continuity
            .then(|| {
                defaults
                    .and_then(|s| s.negative_prompt.clone())
                    .or_else(|| master_continuity.and_then(|c| c.negative_prompt.clone()))
            })
            .flatten();
        let shot_scale = self
            .inherit_continuity
            .then(|| {
                defaults
                    .and_then(|s| s.shot_scale.clone())
                    .or_else(|| master_continuity.and_then(|c| c.shot_scale.clone()))
            })
            .flatten();
        let no_onscreen_text = self
            .no_onscreen_text
            .or_else(|| {
                self.inherit_continuity
                    .then(|| defaults.and_then(|s| s.no_onscreen_text))
                    .flatten()
            })
            .or(Some(true));
        // Carry the model, format, and continuity lock, not unrelated node IDs,
        // alternate drafts or random seeds. When `lip_sync` is enabled, wire the
        // window-aligned dialogue WAV and enable lip-sync generation.
        ShotSettings {
            video_mode: mode,
            image_reference_ids: Some(if self.reference {
                frames.to_vec()
            } else {
                Vec::new()
            }),
            audio_reference_ids: audio_id.into_iter().collect(),
            keyframes: (!self.reference).then(|| (Some(frames[0]), frames.get(1).copied())),
            aspect_ratio: defaults.and_then(|s| s.aspect_ratio.clone()),
            resolution: defaults.and_then(|s| s.resolution.clone()),
            service_id: defaults.and_then(|s| s.service_id.clone()),
            model_id: defaults.and_then(|s| s.model_id.clone()),
            seconds: Some((self.end - self.start).div_ceil(self.fps)),
            generate_audio: Some(self.lip_sync),
            count: 1,
            continuity_pack_id,
            anchor_strength,
            negative_prompt,
            no_onscreen_text,
            shot_scale,
            performance_mode: if self.lip_sync {
                Some(self.performance_mode.unwrap_or(PerformanceMode::LipSync))
            } else {
                self.performance_mode.filter(|m| !m.is_default())
            },
            ..Default::default()
        }
    }
}

pub(crate) struct Prepared {
    root: PathBuf,
    clip: Clip,
    source: RetakeSource,
    request: PrepareRetake,
    defaults: Option<Box<ShotSettings>>,
    frames: Vec<Frame>,
    lip_sync_audio: Option<(AudioAsset, FrozenAudioCheck)>,
    keep_audio: bool,
}

impl Drop for Prepared {
    fn drop(&mut self) {
        if !self.keep_audio
            && let Some((asset, _)) = &self.lip_sync_audio
        {
            cleanup_audio_asset(&self.root, asset);
        }
    }
}

fn prepare(
    root: PathBuf,
    clip: Clip,
    defaults: Option<Box<ShotSettings>>,
    request: PrepareRetake,
    lip_sync_job: Option<(FrozenDialogueLine, u32)>,
    stop: Arc<AtomicBool>,
) -> Result<ResultMedia> {
    let source = probe_retake_cached(&root, &clip, &stop, request.source.as_ref())?;
    if request.source.as_ref().is_some_and(|s| s != &source) {
        return Err("原片已更改，请重新打开局部重拍".into());
    }
    if request.fps != source.fps
        || request.end > source.frames
        || request.first_frame >= source.frames
        || request.last_frame.is_some_and(|n| n >= source.frames)
    {
        return Err("指定帧超出原片或帧率不一致".into());
    }
    let bytes = read_asset(&root, &clip)?;
    source.check_bytes(&clip, &bytes)?;
    let mut frames = Vec::with_capacity(2);
    let input = frames::FileGuard::write(&root, &bytes, "mp4")?;
    drop(bytes);
    for index in [Some(request.first_frame), request.last_frame]
        .into_iter()
        .flatten()
    {
        if stop.load(Ordering::Acquire) {
            return Err("已取消准备补拍".into());
        }
        frames.push(frames::extract(&root, &input, index, &stop)?);
    }
    let lip_sync_audio = match lip_sync_job {
        Some((line, win_dur_ms)) => {
            if stop.load(Ordering::Acquire) {
                return Err("已取消准备补拍".into());
            }
            let check = line.check.clone();
            let mut asset =
                render_aligned_dialogue_wav(&root, &[line], win_dur_ms, false, &stop)?;
            asset.prompt = Some(format!(
                "补拍口型对白 · {}–{} 帧",
                request.start,
                request.end - 1
            ));
            Some((asset, check))
        }
        None => None,
    };
    Ok(ResultMedia::RetakeDraft(Box::new(Prepared {
        root,
        clip,
        source,
        request,
        defaults,
        frames,
        lip_sync_audio,
        keep_audio: false,
    })))
}

impl Session {
    /// Local-only edit. A grouped undo removes both anchors and the patch node.
    pub fn video_retake_prepare(&mut self, request: PrepareRetake) -> Result<Id> {
        request.validate()?;
        if self.storage.project.is_none() {
            return Err("请先打开项目".into());
        }
        if let Some(pid) = request.continuity_pack_id
            && !self.board.continuity_packs.contains_key(&pid)
        {
            return Err(format!("找不到一致性锁定包 {pid}"));
        }
        self.jobs.admission(request.node_id)?;
        let node = self.node(request.node_id)?;
        if node.kind != Kind::Video {
            return Err("请选择需要补拍的原片".into());
        }
        let clip = node
            .roll
            .clip(request.take_id)
            .ok_or("该视频节点没有指定候选")?
            .clone();
        let defaults = node.shot.clone();
        let dialogue_line = if let Some(lid) = request.dialogue_line_id {
            let line = node
                .dialogue
                .as_deref()
                .and_then(|t| t.line(lid))
                .ok_or("原片对白轨中找不到指定的对白句")?
                .clone();
            Some(line)
        } else {
            None
        };
        let lip_sync_job = if request.lip_sync {
            let win_start_ms = (u64::from(request.start) * 1000 / u64::from(request.fps)) as u32;
            let win_end_ms = ((u64::from(request.end) * 1000).div_ceil(u64::from(request.fps)))
                .max(u64::from(win_start_ms) + 1) as u32;
            let win_dur_ms = (win_end_ms - win_start_ms).max(MIN_PREPARE_DURATION_MS);
            let frozen = if let Some(line) = dialogue_line.as_ref() {
                if line.start_ms >= win_end_ms || line.end_ms <= win_start_ms {
                    return Err("所选对白句与补拍帧区间没有重叠".into());
                }
                let aid = request
                    .lip_sync_audio_node_id
                    .or_else(|| self.resolve_line_audio_node(line))
                    .ok_or("所选对白句尚未绑定音频且发声角色未配置默认声线")?;
                let track = freeze_single_audio(self, aid, "口型补拍对白")?;
                let rel_start = line.start_ms.saturating_sub(win_start_ms);
                let rel_end = line.end_ms.saturating_sub(win_start_ms).min(win_dur_ms);
                let lead_trim = win_start_ms.saturating_sub(line.start_ms);
                let src_start = line.source_start_ms.unwrap_or(0).saturating_add(lead_trim);
                slice_frozen_line(
                    &track,
                    line.line_id,
                    line.speaker_node_id,
                    DialogueDelivery::SpeakingOnCamera,
                    rel_start,
                    rel_end,
                    src_start,
                    line.source_end_ms,
                    line.gain_deci_db,
                )?
            } else {
                let aid = request
                    .lip_sync_audio_node_id
                    .ok_or("开启口型驱动补拍时请指定音频节点")?;
                let track = freeze_single_audio(self, aid, "口型补拍音频")?;
                slice_frozen_line(
                    &track,
                    1,
                    None,
                    DialogueDelivery::SpeakingOnCamera,
                    0,
                    win_dur_ms,
                    0,
                    None,
                    0,
                )?
            };
            Some((frozen, win_dur_ms))
        } else {
            None
        };
        let root = self.root.clone();
        let task = uid();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        self.jobs.note(if request.lip_sync {
            "正在提取补拍参考帧并裁剪口型对白音频…"
        } else {
            "正在从原片提取补拍参考…"
        });
        self.jobs.start(
            task,
            stop,
            Destination::Retake(request.node_id),
            self.wake.clone(),
            move || prepare(root, clip, defaults, request, lip_sync_job, worker),
        );
        Ok(task)
    }

    pub(crate) fn publish_retake_draft(
        &mut self,
        mut data: Prepared,
    ) -> Result<(Id, Option<Id>, &'static str)> {
        let req = &data.request;
        let node = self.node(req.node_id)?;
        if node.kind != Kind::Video || node.roll.clip(req.take_id) != Some(&data.clip) {
            return Err("原片已更改，未创建补拍镜头".into());
        }
        data.source
            .check_bytes(&data.clip, &read_asset(&self.root, &data.clip)?)?;
        for f in &data.frames {
            f.check(&self.root)?;
        }
        if let Some((asset, check)) = &data.lip_sync_audio {
            check.verify(self, "口型补拍")?;
            if !asset.valid() || check_safe_existing_file(&self.root, &asset.file)?.is_none() {
                return Err("准备好的口型补拍音频文件缺失或无效".into());
            }
        }
        let (w, h) = (data.clip.width as f32, data.clip.height as f32);
        let image_size = [240., (240. * h / w).clamp(112., 360.)];
        let audio_size = Kind::Audio.default_size();
        let video_size = [424., (424. * h / w).clamp(150., 500.)];
        let left_width = if data.lip_sync_audio.is_some() {
            image_size[0].max(audio_size[0])
        } else {
            image_size[0]
        };
        let mut height = (image_size[1] + 100.) * data.frames.len() as f32 - 100.;
        if data.lip_sync_audio.is_some() {
            height += 84. + audio_size[1];
        }
        let group = [left_width + 120. + video_size[0], height.max(video_size[1])];
        let center = [
            node.pos[0] + node.size[0] + 128. + group[0] * 0.5,
            node.pos[1] + node.size[1] * 0.5,
        ];
        let [x, y] = self.centered_slot(group, center);
        let lip_asset = data.lip_sync_audio.as_ref().map(|(a, _)| a.clone());
        let id = self.transaction(|s| {
            let mut images = Vec::with_capacity(data.frames.len());
            let top_y = y + (group[1] - height) * 0.5;
            for (i, frame) in data.frames.iter().enumerate() {
                let name = if req.reference {
                    "画面参考"
                } else if i == 0 {
                    "起幅"
                } else {
                    "收幅"
                };
                let pos = [x, top_y + (image_size[1] + 100.) * i as f32];
                let id = s.create_sized(
                    Kind::Image,
                    pos,
                    &format!("{name} · {} 帧", frame.index),
                    "",
                    None,
                    image_size,
                )?;
                s.board.nodes.get_mut(&id).unwrap().image = Some(frame.file.rel.clone());
                images.push(id);
            }
            let audio_id = if let Some(asset) = lip_asset {
                let ay = top_y + (image_size[1] + 100.) * data.frames.len() as f32 - 16.;
                let aid = s.create_sized(
                    Kind::Audio,
                    [x, ay],
                    &format!("补拍口型音频 · {}–{} 帧", req.start, req.end - 1),
                    asset.prompt.as_deref().unwrap_or(""),
                    None,
                    audio_size,
                )?;
                s.board.nodes.get_mut(&aid).unwrap().audio = Some(asset);
                Some(aid)
            } else {
                None
            };
            let pos = [
                x + left_width + 120.,
                y + (group[1] - video_size[1]) * 0.5,
            ];
            let title = format!("补拍 · {}–{} 帧", req.start, req.end - 1);
            let id = s.create_sized(
                Kind::Video,
                pos,
                &title,
                req.prompt.trim(),
                None,
                video_size,
            )?;
            for &source in &images {
                s.link(source, id, true)?;
            }
            if let Some(aid) = audio_id {
                s.link(aid, id, true)?;
            }
            let master_cont = data
                .clip
                .generation
                .as_ref()
                .and_then(|o| o.continuity.as_deref());
            let shot = req.draft(&images, audio_id, data.defaults.as_deref(), master_cont);
            shot.validate(Kind::Video)?;
            let new = s.board.nodes.get_mut(&id).unwrap();
            new.shot = Some(Box::new(shot));
            new.retake_plan = Some(Box::new(RetakeLink {
                node_id: req.node_id,
                take_id: req.take_id,
                start: req.start,
                end: req.end,
                fps: req.fps,
                first_frame: req.first_frame,
                last_frame: req.last_frame,
                dialogue_line_id: req.dialogue_line_id,
                digest: data.source.fingerprint().into(),
            }));
            Ok(id)
        })?;
        for f in &mut data.frames {
            f.file.keep = true;
        }
        data.keep_audio = true;
        Ok((
            id,
            None,
            if req.lip_sync {
                "已创建口型驱动补拍镜头及对齐对白音频"
            } else {
                "已创建补拍镜头，请在画布检查模型和提示词"
            },
        ))
    }
}
