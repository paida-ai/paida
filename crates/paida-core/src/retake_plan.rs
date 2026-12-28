//! Create a normal video draft from bounded, local reference frames. No
//! provider receives anything until an explicit video_generate operation.
use crate::{
    Session,
    canvas::{Id, Kind},
    continuity::{ContinuityTrace, MAX_SAFE_ID},
    generation::AnchorStrength,
    jobs::{Destination, ResultMedia},
    project::uid,
    render::{ShotSettings, VideoMode},
    session::Result,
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
        if self.prompt.len() > 32_768 || self.prompt.contains('\0') {
            return Err("请缩短补拍提示词或移除无效字符".into());
        }
        Ok(())
    }

    fn draft(
        &self,
        frames: &[Id],
        defaults: Option<&ShotSettings>,
        master_continuity: Option<&ContinuityTrace>,
    ) -> ShotSettings {
        let mode = if self.reference || self.anchored_reference {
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
        // audio, alternate drafts or random seeds. Original dialogue stays on the master.
        ShotSettings {
            video_mode: mode,
            image_reference_ids: Some(if self.reference {
                frames.to_vec()
            } else {
                Vec::new()
            }),
            keyframes: (!self.reference).then(|| (Some(frames[0]), frames.get(1).copied())),
            aspect_ratio: defaults.and_then(|s| s.aspect_ratio.clone()),
            resolution: defaults.and_then(|s| s.resolution.clone()),
            service_id: defaults.and_then(|s| s.service_id.clone()),
            model_id: defaults.and_then(|s| s.model_id.clone()),
            seconds: Some((self.end - self.start).div_ceil(self.fps)),
            generate_audio: Some(false),
            count: 1,
            continuity_pack_id,
            anchor_strength,
            negative_prompt,
            no_onscreen_text,
            shot_scale,
            ..Default::default()
        }
    }
}

pub(crate) struct Prepared {
    clip: Clip,
    source: RetakeSource,
    request: PrepareRetake,
    defaults: Option<Box<ShotSettings>>,
    frames: Vec<Frame>,
}

fn prepare(
    root: PathBuf,
    clip: Clip,
    defaults: Option<Box<ShotSettings>>,
    request: PrepareRetake,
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
    Ok(ResultMedia::RetakeDraft(Box::new(Prepared {
        clip,
        source,
        request,
        defaults,
        frames,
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
        let root = self.root.clone();
        let task = uid();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        self.jobs.note("正在从原片提取补拍参考…");
        self.jobs.start(
            task,
            stop,
            Destination::Retake(request.node_id),
            self.wake.clone(),
            move || prepare(root, clip, defaults, request, worker),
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
        let (w, h) = (data.clip.width as f32, data.clip.height as f32);
        let image_size = [240., (240. * h / w).clamp(112., 360.)];
        let video_size = [424., (424. * h / w).clamp(150., 500.)];
        let height = (image_size[1] + 100.) * data.frames.len() as f32 - 100.;
        let group = [
            image_size[0] + 120. + video_size[0],
            height.max(video_size[1]),
        ];
        let center = [
            node.pos[0] + node.size[0] + 128. + group[0] * 0.5,
            node.pos[1] + node.size[1] * 0.5,
        ];
        let [x, y] = self.centered_slot(group, center);
        let id = self.transaction(|s| {
            let mut images = Vec::with_capacity(data.frames.len());
            for (i, frame) in data.frames.iter().enumerate() {
                let name = if req.reference {
                    "画面参考"
                } else if i == 0 {
                    "起幅"
                } else {
                    "收幅"
                };
                let pos = [
                    x,
                    y + (group[1] - height) * 0.5 + (image_size[1] + 100.) * i as f32,
                ];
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
            let pos = [
                x + image_size[0] + 120.,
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
            let master_cont = data
                .clip
                .generation
                .as_ref()
                .and_then(|o| o.continuity.as_deref());
            let shot = req.draft(&images, data.defaults.as_deref(), master_cont);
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
                digest: data.source.fingerprint().into(),
            }));
            Ok(id)
        })?;
        for f in &mut data.frames {
            f.file.keep = true;
        }
        Ok((id, None, "已创建补拍镜头，请在画布检查模型和提示词"))
    }
}
