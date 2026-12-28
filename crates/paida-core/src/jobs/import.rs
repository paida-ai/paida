//! Local file imports, chunked uploads, and position-aware attachment onto the board.
use super::{Destination, Origin, ResultMedia};
use crate::{
    Session,
    audio::{
        self, cleanup_audio_asset, is_audio_extension, normalize_audio_bytes, normalize_audio_file,
    },
    canvas::{Id, Kind, Point},
    media::inspect_video,
    project::{import_file, uid},
    render::{ShotSettings, VideoMode},
    session::Change,
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

fn valid_point(p: Point) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() <= 10_000_000.)
}

fn new_destination(target: Option<Id>, position: Option<Point>) -> Result<Destination, String> {
    if let Some(id) = target {
        return Ok(Destination::Into(id));
    }
    match position {
        Some(pos) if valid_point(pos) => Ok(Destination::NewAt(pos)),
        Some(_) => Err("落点位置超出画布范围".into()),
        None => Ok(Destination::New),
    }
}

/// A frame is a role in an existing shot. File arrival order never picks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FrameRole {
    First,
    Last,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct FrameBinding {
    role: FrameRole,
    expected: Option<Id>,
    linked: bool,
    service: Option<String>,
    model: Option<String>,
}

impl Session {
    pub fn import_reference(&mut self, input_for: Id, path: PathBuf) -> Result<(), String> {
        self.queue_reference(input_for, path).map(drop)
    }

    pub fn queue_reference(&mut self, owner: Id, path: PathBuf) -> Result<Id, String> {
        let target = self.reference_target(owner, None)?;
        self.import_to(target, path, None)
    }

    pub fn queue_keyframe(
        &mut self,
        owner: Id,
        role: FrameRole,
        path: PathBuf,
    ) -> Result<Id, String> {
        let target = self.reference_target(owner, Some(role))?;
        self.import_to(target, path, None)
    }

    /// A byte upload shares the desktop import path and its input/size checks.
    /// The transport never supplies a path on the machine running the service.
    pub fn upload_reference(
        &mut self,
        owner: Id,
        role: Option<FrameRole>,
        extension: &str,
        bytes: Vec<u8>,
    ) -> Result<Id, String> {
        let target = self.reference_target(owner, role)?;
        self.upload_into(target, extension, bytes)
    }

    fn frame_settings(&self, id: Id) -> Result<&ShotSettings, String> {
        let node = self.node(id)?;
        node.shot
            .as_deref()
            .filter(|shot| node.kind == Kind::Video && shot.video_mode == VideoMode::FirstLastFrame)
            .ok_or_else(|| "请先将目标视频设为首尾帧模式".into())
    }

    fn frame_slots(&self, id: Id, settings: &ShotSettings) -> (Option<Id>, Option<Id>) {
        if let Some(pair) = settings.keyframes {
            return pair;
        }
        let explicit = settings
            .service_id
            .as_deref()
            .zip(settings.model_id.as_deref())
            .is_some_and(|(service, model)| {
                self.services
                    .profiles()
                    .iter()
                    .any(|p| p.id == service && p.has_model_routes(model))
            });
        if explicit {
            return (None, None);
        }
        // Older shots inferred the first two slots from the ordered links.
        // Preserve the opposite slot when one frame is replaced.
        let existing = self.linked_images(id);
        (existing.first().copied(), existing.get(1).copied())
    }

    pub fn pending_keyframe(&self, id: Id, role: FrameRole) -> bool {
        self.jobs.waiting.values().any(|(target, _)| {
            matches!(target,
            Destination::ReferenceFor(owner,Some(binding)) if *owner==id && binding.role==role)
        })
    }

    fn frame_binding(&self, id: Id, role: FrameRole) -> Result<FrameBinding, String> {
        let settings = self.frame_settings(id)?;
        let (first, last) = self.frame_slots(id, settings);
        let expected = match role {
            FrameRole::First => first,
            FrameRole::Last => last,
        };
        Ok(FrameBinding {
            role,
            expected,
            linked: expected.is_some_and(|source| self.board.has_link(source, id)),
            model: settings.model_id.clone(),
            service: settings.service_id.clone(),
        })
    }

    fn reference_target(&self, id: Id, role: Option<FrameRole>) -> Result<Destination, String> {
        if self.board.get(id).is_none_or(|n| {
            !matches!(
                n.kind,
                Kind::Text | Kind::Video | Kind::Image | Kind::Audio | Kind::Stage3D
            )
        }) {
            return Err("请先选择可连接参考素材的目标节点".into());
        }
        let binding = if let Some(role) = role {
            if self.pending_keyframe(id, role) {
                return Err("该帧正在导入，请等待完成后再更换".into());
            }
            Some(Box::new(self.frame_binding(id, role)?))
        } else {
            None
        };
        Ok(Destination::ReferenceFor(id, binding))
    }

    fn attach_keyframe(
        &mut self,
        owner: Id,
        binding: &FrameBinding,
        media: ResultMedia,
    ) -> Result<(Id, Option<Id>, &'static str), String> {
        if !matches!(media, ResultMedia::Still(..)) {
            return Err("首尾帧仅支持图片".into());
        }
        // The other slot may have completed while this file was decoding.
        // Preserve that change and every shot parameter outside this slot.
        if self.frame_binding(owner, binding.role)? != *binding {
            return Err("目标帧或模型已更改，保留新选择，未绑定导入图片".into());
        }
        let mut shot = self.frame_settings(owner)?.clone();
        let mut frames = self.frame_slots(owner, &shot);
        self.transaction(move |s| {
            let (source, _, _) = s.attach(Destination::ReferenceFor(owner, None), media)?;
            let message = match binding.role {
                FrameRole::First => {
                    frames.0 = Some(source);
                    "已绑定首帧"
                }
                FrameRole::Last => {
                    frames.1 = Some(source);
                    "已绑定尾帧"
                }
            };
            shot.keyframes = Some(frames);
            s.update_node_with_shot(owner, None, None, None, None, None, Some(shot))?;
            Ok((source, None, message))
        })
    }

    pub fn import_media(&mut self, target: Option<Id>, file: PathBuf) -> Result<(), String> {
        self.queue_import(target, file).map(drop)
    }
    pub fn queue_import(&mut self, target: Option<Id>, file: PathBuf) -> Result<Id, String> {
        self.queue_import_at(target, file, None)
    }
    pub fn queue_import_at(
        &mut self,
        target: Option<Id>,
        file: PathBuf,
        position: Option<Point>,
    ) -> Result<Id, String> {
        self.import_to(new_destination(target, position)?, file, None)
    }
    /// Transport callers supply media bytes, never a path on the service host.
    pub fn upload(
        &mut self,
        target: Option<Id>,
        extension: &str,
        bytes: Vec<u8>,
    ) -> Result<Id, String> {
        self.upload_at(target, extension, bytes, None)
    }
    pub fn upload_at(
        &mut self,
        target: Option<Id>,
        extension: &str,
        bytes: Vec<u8>,
        position: Option<Point>,
    ) -> Result<Id, String> {
        let dest = new_destination(target, position)?;
        self.upload_into(dest, extension, bytes)
    }

    fn upload_into(
        &mut self,
        dest: Destination,
        extension: &str,
        bytes: Vec<u8>,
    ) -> Result<Id, String> {
        let ext = extension.to_ascii_lowercase();
        if !(matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "mp4" | "m4v" | "mov" | "webm" | "mkv"
        ) || is_audio_extension(&ext))
            || bytes.is_empty()
            || bytes.len() > 16 * 1024 * 1024
        {
            return Err("请选择 16 MiB 以内的常用图片、视频或音频".into());
        }
        let rel = PathBuf::from(crate::project::MEDIA).join(format!("{}.{ext}", uid()));
        self.import_to(dest, rel, Some(Origin::Bytes(bytes)))
    }
    pub fn start_upload_at(
        &mut self,
        target: Option<Id>,
        extension: &str,
        total: u64,
        position: Option<Point>,
    ) -> Result<Id, String> {
        if target.is_none() && position.is_some_and(|p| !valid_point(p)) {
            return Err("落点位置超出画布范围".into());
        }
        let id = self.start_upload(target, extension, total)?;
        self.upload_positions
            .retain(|upload_id, _| self.uploads.contains_key(upload_id));
        if target.is_none()
            && let Some(pos) = position
        {
            self.upload_positions.insert(id, pos);
        }
        Ok(id)
    }
    pub fn finish_upload(&mut self, id: Id) -> Result<Id, String> {
        let part = self.uploads.get(&id).ok_or("未找到上传记录")?;
        if part.total != part.written {
            return Err("上传尚未完成".into());
        }
        if self.jobs.waiting.len() >= 8 {
            return Err("请稍后再提交".into());
        }
        let position = self.upload_positions.remove(&id);
        let item = self.uploads.remove(&id).unwrap();
        let ext = item
            .path
            .extension()
            .and_then(|s| s.to_str())
            .ok_or("没有文件格式")?;
        let rel = PathBuf::from(crate::project::MEDIA).join(format!("{}.{ext}", uid()));
        let dest = new_destination(item.target, position)?;
        self.on_origin_canvas(item.canvas_id, move |s| {
            s.import_to(dest, rel, Some(Origin::Stream(item)))
        })
    }
    fn import_to(
        &mut self,
        target: Destination,
        file: PathBuf,
        upload: Option<Origin>,
    ) -> Result<Id, String> {
        if self.storage.project.is_none() {
            return Err("示例项目只读".into());
        }
        if self.jobs.waiting.len() >= 8 {
            return Err("请等本批素材导入完成".into());
        }
        let root = self.root.clone();
        let ext = file
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let img = matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp");
        let is_audio = is_audio_extension(&ext);
        if let Destination::ReferenceFor(id, binding) = &target
            && !img
            && (binding.is_some() || matches!(self.node(*id)?.kind, Kind::Text | Kind::Stage3D))
        {
            return Err("此参考位置仅支持 PNG、JPEG 或 WebP 图片".into());
        }
        if let Destination::Into(id) = target {
            let kind = self.board.get(id).ok_or("找不到导入目标")?.kind;
            if img && self.jobs.waiting(id) {
                return Err("此图片已有处理任务".into());
            }
            let expected = if img {
                Kind::Image
            } else if is_audio {
                Kind::Audio
            } else {
                Kind::Video
            };
            if kind != expected {
                return Err("素材类型不匹配".into());
            }
        }
        self.jobs.note("正在导入素材");
        let task = uid();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        self.jobs
            .start(task, stop, target, self.wake.clone(), move || {
                if is_audio {
                    crate::media::check_helpers()?;
                    let asset =
                        match upload {
                            Some(Origin::Stream(part)) => {
                                let staged_rel = PathBuf::from(crate::project::MEDIA)
                                    .join(format!(".audio-in-{}.{}", uid(), ext));
                                let staged_path = root.join(&staged_rel);
                                part.publish(&root, &staged_rel)?;
                                let res =
                                    normalize_audio_file(&root, &staged_path, uid(), &stop_flag);
                                let _ = std::fs::remove_file(&staged_path);
                                res?
                            }
                            Some(Origin::Bytes(bytes)) => {
                                normalize_audio_bytes(&root, &ext, &bytes, uid(), &stop_flag)?
                            }
                            None => normalize_audio_file(&root, &file, uid(), &stop_flag)?,
                        };
                    if stop_flag.load(std::sync::atomic::Ordering::Acquire) {
                        cleanup_audio_asset(&root, &asset);
                        return Err("已取消音频处理".into());
                    }
                    return Ok(ResultMedia::Audio(asset));
                }
                if !img {
                    crate::media::check_helpers()?;
                }
                let rel = if let Some(Origin::Stream(part)) = upload {
                    part.publish(&root, &file)?;
                    file
                } else if let Some(Origin::Bytes(bytes)) = upload {
                    use std::io::Write;
                    let path = root.join(&file);
                    let mut out =
                        std::fs::File::create_new(&path).map_err(|_| "无法在项目中创建素材")?;
                    if out.write_all(&bytes).and_then(|_| out.sync_all()).is_err() {
                        drop(out);
                        let _ = std::fs::remove_file(&path);
                        return Err("素材写入失败".into());
                    }
                    file
                } else {
                    import_file(&root, &file).map_err(|e| e.to_string())?
                };
                if img {
                    let src = crate::imagery::load(&root.join(&rel))?;
                    Ok(ResultMedia::Still(
                        rel,
                        crate::imagery::display_size(src.width(), src.height(), 288.),
                    ))
                } else {
                    inspect_video(&root, rel, uid()).map(ResultMedia::Video)
                }
            });
        Ok(task)
    }
    pub(super) fn attach(
        &mut self,
        target: Destination,
        media: ResultMedia,
    ) -> Result<(Id, Option<Id>, &'static str), String> {
        if let Destination::ReferenceFor(owner, Some(binding)) = &target {
            return self.attach_keyframe(*owner, binding, media);
        }
        if let ResultMedia::Generated(data) = media {
            return self.publish_generation(*data);
        }
        if let ResultMedia::Audio(asset) = media {
            return self.attach_audio(target, asset);
        }
        if let ResultMedia::Recut(result) = media {
            return self.publish_recut(*result);
        }
        if let ResultMedia::DialogueAudio(result) = media {
            return self.publish_dialogue_audio(*result);
        }
        if let ResultMedia::DialogueMix(result) = media {
            return self.publish_dialogue_mix(*result);
        }
        if let ResultMedia::RetakeDraft(draft) = media {
            return self.publish_retake_draft(*draft);
        }
        if let ResultMedia::Retake(result) = media {
            return self.publish_retake(*result);
        }
        if let ResultMedia::Timeline(result) = media {
            return self.publish_timeline(*result);
        }
        if let ResultMedia::StageVideo(video) = media {
            return self.publish_stage_video(*video);
        }
        let kind = match &media {
            ResultMedia::Copy(_)
            | ResultMedia::Generated(_)
            | ResultMedia::Recovery(_)
            | ResultMedia::Audio(_)
            | ResultMedia::Written(_)
            | ResultMedia::StageVideo(_)
            | ResultMedia::Recut(_)
            | ResultMedia::DialogueAudio(_)
            | ResultMedia::DialogueMix(_)
            | ResultMedia::RetakeDraft(_)
            | ResultMedia::Retake(_)
            | ResultMedia::Timeline(_)
            | ResultMedia::AudioOutcome(_) => {
                unreachable!()
            }
            ResultMedia::Still(..) | ResultMedia::Derived(..) => Kind::Image,
            ResultMedia::Video(_) => Kind::Video,
        };
        if let ResultMedia::Derived(data, origin) = media {
            let source = target.node().ok_or("缺少来源")?;
            let n = self
                .node(source)
                .map_err(|_| "来源节点已删除，文件保留在项目素材中")?;
            if n.image.as_ref() != Some(&data.recipe.source)
                || origin
                    .as_ref()
                    .is_some_and(|o| !o.source_matches(n, &self.root, &data.recipe.source))
            {
                return Err("原图已更换，结果保存在项目素材中，未连接到新图".into());
            }
            let pos = self.beside(source, data.size)?;
            let id = self.board.add(Kind::Image, pos, data.title);
            let mut node = self.node(id)?.clone();
            node.image = Some(data.image);
            node.recipe = Some(data.recipe);
            node.generation = origin;
            node.size = data.size;
            node.prompt = data.prompt;
            self.board.put(node);
            self.board.connect(source, id);
            self.record(Change::Remove(vec![id]));
            if self.selected.as_slice() == [source] {
                self.selected = vec![id];
            }
            return Ok((id, None, "已生成独立节点，原图保留"));
        }
        let id = if let Some(id) = target.node() {
            self.node(id)
                .map_err(|_| "目标已移除，素材已保存在项目目录")?;
            if let Destination::ReferenceFor(owner, _) = target {
                self.link_import(owner, &media)
            } else {
                id
            }
        } else if let Destination::NewAt(anchor) = target {
            let name = if kind == Kind::Image {
                "参考图"
            } else {
                "视频"
            };
            let [w, h] = self.creative_size(kind, None);
            let title = format!("{name} {:02}", self.board.cursor() + 1);
            self.create(kind, [anchor[0] - w * 0.5, anchor[1] - h * 0.5], &title, "")?
        } else {
            self.create_centered(
                kind,
                self.board.view.world(self.viewport.center()),
                if kind == Kind::Image {
                    "参考图"
                } else {
                    "视频"
                },
            )?
        };
        let before = self.node(id)?.clone();
        let result = match media {
            ResultMedia::Copy(_)
            | ResultMedia::Derived(..)
            | ResultMedia::Generated(_)
            | ResultMedia::Recovery(_)
            | ResultMedia::Audio(_)
            | ResultMedia::Written(_)
            | ResultMedia::StageVideo(_)
            | ResultMedia::Recut(_)
            | ResultMedia::DialogueAudio(_)
            | ResultMedia::DialogueMix(_)
            | ResultMedia::RetakeDraft(_)
            | ResultMedia::Retake(_)
            | ResultMedia::Timeline(_)
            | ResultMedia::AudioOutcome(_) => {
                unreachable!()
            }
            ResultMedia::Still(path, size) => {
                let mut node = before.clone();
                node.image = Some(path);
                node.recipe = None;
                node.generation = None;
                if !self.keep_drama_card_size() {
                    node.size = size;
                }
                self.board.put(node);
                (id, None, "图片已导入")
            }
            ResultMedia::Video(clip) => {
                let count = before.roll.len();
                if count == 0 && !self.keep_drama_card_size() {
                    let mut n = before.clone();
                    let aspect = clip.width as f32 / clip.height as f32;
                    let w = 426_f32.min(430. * aspect);
                    n.size = [w, w / aspect];
                    self.board.put(n);
                }
                self.jobs.ready_posters.push(clip.file.clone());
                let take = clip.id;
                if !self.board.receive(id, clip) {
                    return Err("候选未加入，原版本保留".into());
                }
                (
                    id,
                    Some(take),
                    if count == 0 {
                        "回片已就绪"
                    } else {
                        "新候选已加入 · 点击右上角比较"
                    },
                )
            }
        };
        if matches!(target, Destination::Into(_) | Destination::Generate(_)) {
            self.record(Change::Replace(Box::new(before)));
        }
        self.changed();
        Ok(result)
    }
    fn attach_audio(
        &mut self,
        target: Destination,
        asset: audio::AudioAsset,
    ) -> Result<(Id, Option<Id>, &'static str), String> {
        let outcome = match target {
            Destination::Into(id) => {
                if self.node(id)?.kind != Kind::Audio {
                    Err("素材类型不匹配".into())
                } else {
                    self.publish_audio_asset(Some(id), asset.clone(), &[], false)
                        .map(|r| {
                            (
                                r.node_id,
                                Some(r.asset_id),
                                if r.created_node {
                                    "已创建独立音频节点，保留原音频"
                                } else {
                                    "音频已导入"
                                },
                            )
                        })
                }
            }
            Destination::ReferenceFor(owner, _) => self.transaction(|s| {
                s.node(owner).map_err(|_| "目标已移除，未写入画布")?;
                let media = ResultMedia::Audio(asset.clone());
                let id = s.link_import(owner, &media);
                let res = s.publish_audio_asset(Some(id), asset.clone(), &[], false)?;
                Ok((res.node_id, Some(res.asset_id), "参考音频已导入"))
            }),
            Destination::NewAt(anchor) => self.transaction(|s| {
                let [w, h] = Kind::Audio.default_size();
                let title = format!("音频 {:02}", s.board.cursor() + 1);
                let id = s.create(
                    Kind::Audio,
                    [anchor[0] - w * 0.5, anchor[1] - h * 0.5],
                    &title,
                    "",
                )?;
                let res = s.publish_audio_asset(Some(id), asset.clone(), &[], false)?;
                Ok((res.node_id, Some(res.asset_id), "音频已导入"))
            }),
            Destination::New => self.transaction(|s| {
                let id = s.create_centered(
                    Kind::Audio,
                    s.board.view.world(s.viewport.center()),
                    "音频",
                )?;
                let res = s.publish_audio_asset(Some(id), asset.clone(), &[], false)?;
                Ok((res.node_id, Some(res.asset_id), "音频已导入"))
            }),
            Destination::Copy
            | Destination::Generate(_)
            | Destination::TextGenerate(_)
            | Destination::AudioGenerate(_)
            | Destination::Picture(_)
            | Destination::StageVideo(_)
            | Destination::Recut(_)
            | Destination::DialogueAudio(_)
            | Destination::DialogueMix(_)
            | Destination::Retake(_)
            | Destination::Timeline(_)
            | Destination::Recover { .. } => Err("无效的音频导入目标".into()),
        };
        if outcome.is_err() {
            cleanup_audio_asset(&self.root, &asset);
        }
        outcome
    }
    fn link_import(&mut self, owner: Id, media: &ResultMedia) -> Id {
        let source = &self.board.nodes[&owner];
        let (kind, size, title) = match media {
            ResultMedia::Still(_, size) => (Kind::Image, *size, "参考图"),
            ResultMedia::Audio(_) => (Kind::Audio, Kind::Audio.default_size(), "参考音频"),
            ResultMedia::Copy(_)
            | ResultMedia::Derived(..)
            | ResultMedia::Generated(_)
            | ResultMedia::Recovery(_)
            | ResultMedia::Written(_)
            | ResultMedia::StageVideo(_)
            | ResultMedia::Recut(_)
            | ResultMedia::DialogueAudio(_)
            | ResultMedia::DialogueMix(_)
            | ResultMedia::RetakeDraft(_)
            | ResultMedia::Retake(_)
            | ResultMedia::Timeline(_)
            | ResultMedia::AudioOutcome(_) => {
                unreachable!()
            }
            ResultMedia::Video(v) => {
                let ratio = v.width as f32 / v.height as f32;
                let width = 426_f32.min(430. * ratio);
                (Kind::Video, [width, width / ratio], "参考视频")
            }
        };
        let size = if self.keep_drama_card_size() {
            self.creative_size(kind, None)
        } else {
            size
        };
        let x = source.pos[0] - size[0] - 110.;
        let y = source.pos[1] + (source.size[1] - size[1]) * 0.5;
        let pos = (0..=self.board.nodes.len() + 1)
            .flat_map(|i| [i as f32, -(i as f32)])
            .map(|i| [x, y + i * (size[1] + 68.)])
            .find(|[x, y]| {
                self.board
                    .in_rect([x - 22., y - 40.], [x + size[0] + 22., y + size[1] + 20.])
                    .is_empty()
            })
            .unwrap_or([x, y]);
        let new_id = self.board.add(kind, pos, title);
        if self.keep_drama_card_size() {
            let mut node = self.board.nodes[&new_id].clone();
            node.size = size;
            self.board.put(node);
        }
        self.board.connect(new_id, owner);
        self.record(Change::Remove(vec![new_id]));
        new_id
    }
}
