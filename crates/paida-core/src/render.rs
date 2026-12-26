//! Snapshot project inputs before dispatch. Adapters never see a filesystem path.
//! Returned bytes pass through the same validation as imported media.
pub(crate) mod mentions;
mod texts;
pub mod video_mode;
pub use mentions::{has_image_mentions, image_mention, image_mentions, mentioned_images};
pub use video_mode::{VideoMode, capability_for, capability_for_services};

use crate::{
    Session,
    canvas::{Id, Kind},
    generation::{self, Capability, Dimensions, Input, Observer, Profile, RequestExtras},
    imagery::{self},
    media,
    project::{MEDIA, uid},
    session::{Change, Result},
    video::Clip,
};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Default, Clone, Debug)]
pub struct Options {
    pub service_id: Option<String>,
    pub model: Option<String>,
    pub references: Option<Vec<Id>>,
    /// Explicit, ordered text references. Empty never implies all linked texts.
    pub text_reference_ids: Vec<Id>,
    /// Video reference mode (`reference` or `first_last_frame`). Only valid for video nodes.
    pub video_mode: Option<VideoMode>,
    pub size: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub seed: Option<u32>,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub generate_audio: Option<bool>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub service_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub capability: Capability,
    pub references: Vec<Id>,
    /// Ordered IDs actually used by this result. Never store a copy of the
    /// source bodies or the derived wire prompt in the project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_reference_ids: Vec<Id>,
    pub seed: Option<u32>,
}
pub(crate) struct Plan {
    pub node: Id,
    pub profile: Profile,
    pub active_model: String,
    pub capability: Capability,
    pub prompt: String,
    pub(crate) wire_prompt: String,
    /// Only director confirmations freeze the reviewed files in memory. All
    /// other plans keep the ordinary lazy image-loading path.
    pub(crate) frozen: Option<Vec<Vec<u8>>>,
    text_reference_chars: usize,
    pub originals: Vec<(Id, PathBuf)>,
    pub prior: Option<PathBuf>,
    pub previous_prompt: String,
    pub options: Options,
}

pub(crate) struct Generated {
    pub node: Id,
    pub originals: Vec<(Id, PathBuf)>,
    pub prior: Option<PathBuf>,
    pub previous_prompt: String,
    pub origin: Origin,
    pub prompt: String,
    pub media: Returned,
}
pub(crate) enum Returned {
    Image(PathBuf, [f32; 2]),
    Video(Clip),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Estimate {
    pub node_id: Id,
    pub capability: Capability,
    pub service_id: String,
    pub model: Option<String>,
    pub reference_ids: Vec<Id>,
    pub text_reference_ids: Vec<Id>,
    pub text_reference_chars: usize,
    pub size: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub generate_audio: Option<bool>,
    pub estimate: Option<generation::provider_js::Quote>,
    pub charge: &'static str,
}

fn normalize_param(raw: Option<&str>, label: &str, max_bytes: usize) -> Result<Option<String>> {
    let Some(s) = raw else {
        return Ok(None);
    };
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.len() > max_bytes || trimmed.chars().any(char::is_control) {
        return Err(format!("{label}格式无效"));
    }
    Ok(Some(trimmed.to_owned()))
}

fn resolve_media_model<'a>(
    services: &'a generation::Catalogue,
    cap: Capability,
    service_id: Option<&str>,
    model_id: Option<&str>,
) -> Result<(&'a Profile, String)> {
    if let Some(sid) = service_id
        && sid.trim().is_empty()
    {
        return Err("服务编号不能为空".into());
    }
    let requested = model_id.map(str::trim).filter(|s| !s.is_empty());
    let (profile, selected) = match services.resolve_model(cap, service_id, requested) {
        Ok(pair) => pair,
        Err(err) if requested.is_some() && err.starts_with("所选模型 ") => {
            return Err(format!("服务未声明此模型或不支持该能力：{err}"));
        }
        Err(err) => return Err(err),
    };
    let active_model = if !profile.models.is_empty() || requested.is_some() {
        selected.id
    } else {
        profile.model.trim().to_owned()
    };
    Ok((profile, active_model))
}

#[allow(clippy::too_many_arguments)]
fn quote_for(
    profile: &Profile,
    active_model: &str,
    cap: Capability,
    aspect_ratio: Option<&str>,
    resolution: Option<&str>,
    seconds: Option<u32>,
    generate_audio: Option<bool>,
    image_count: usize,
    has_mask: bool,
) -> Result<Option<generation::provider_js::Quote>> {
    let mut selection = serde_json::Map::new();
    if !active_model.is_empty() {
        selection.insert("model".into(), serde_json::json!(active_model));
    }
    selection.insert("capability".into(), serde_json::json!(cap));
    if let Some(ar) = aspect_ratio {
        selection.insert("aspect_ratio".into(), serde_json::json!(ar));
    }
    if let Some(res) = resolution {
        selection.insert("resolution".into(), serde_json::json!(res));
    }
    if let Some(secs) = seconds {
        selection.insert("seconds".into(), serde_json::json!(secs));
    }
    if let Some(ga) = generate_audio {
        selection.insert("generate_audio".into(), serde_json::json!(ga));
    }
    if image_count > 0 {
        selection.insert("image_count".into(), serde_json::json!(image_count));
    }
    if has_mask {
        selection.insert("has_mask".into(), serde_json::json!(true));
    }
    let stop = AtomicBool::new(false);
    generation::provider_quote(profile, &serde_json::Value::Object(selection), &stop)
}
pub fn capability(kind: Kind, has_reference: bool) -> Result<Capability> {
    match (kind, has_reference) {
        (Kind::Image, false) => Ok(Capability::Image),
        (Kind::Image, true) => Ok(Capability::Edit),
        (Kind::Video, false) => Ok(Capability::Video),
        (Kind::Video, true) => Ok(Capability::ImageToVideo),
        _ => Err("请选择图片或视频节点".into()),
    }
}

/// A video contributes only its selected poster. A 3D stage contributes only
/// its saved preview. Regular canvas generation still requires image nodes.
pub(crate) fn reference_image(node: &crate::canvas::Node) -> Option<PathBuf> {
    match node.kind {
        Kind::Image => node.image.clone(),
        Kind::Stage3D => node.stage.as_ref()?.poster.clone(),
        Kind::Video => Some(node.roll.main()?.poster()),
        _ => None,
    }
}

impl Session {
    pub fn linked_images(&self, id: Id) -> Vec<Id> {
        self.board
            .inputs(id)
            .into_iter()
            .filter(|n| self.board.get(*n).is_some_and(|item| item.image.is_some()))
            .collect()
    }
    pub(crate) fn plan(&self, id: Id, kind: Kind, prompt: &str, options: Options) -> Result<Plan> {
        if self.storage.project.is_none() {
            return Err("请先打开项目".into());
        }
        self.plan_from_inputs(id, kind, prompt, options)
    }

    /// Also used by the director's scoped, in-memory projection of a future
    /// target. This does not enqueue, mutate a real board or contact a provider.
    pub(crate) fn plan_from_inputs(
        &self,
        id: Id,
        kind: Kind,
        prompt: &str,
        options: Options,
    ) -> Result<Plan> {
        let n = self.node(id)?;
        if n.kind != kind || n.camera().is_some() {
            return Err("生成任务与节点类型不匹配".into());
        }
        let ids = options
            .references
            .clone()
            .unwrap_or_else(|| self.linked_images(id));
        let mut seen = BTreeSet::new();
        let mut originals = Vec::new();
        for &i in &ids {
            if !seen.insert(i) {
                return Err("请勿重复引用同一张图片".into());
            }
            let item = self.node(i)?;
            let path = item.image.as_ref().ok_or("参考节点没有图片")?;
            if !self.root.join(path).is_file() {
                return Err("参考图片缺失，未提交".into());
            }
            originals.push((i, path.clone()));
        }
        if options.video_mode == Some(VideoMode::FirstLastFrame) && has_image_mentions(prompt) {
            return Err("首尾帧模式不使用 @图片 标记，请移除标记或切回全能参考".into());
        }
        let cap = capability_for_services(
            &self.services,
            options.service_id.as_deref(),
            kind,
            originals.len(),
            options.video_mode,
        )?;
        let norm_ratio = normalize_param(options.aspect_ratio.as_deref(), "画幅比例", 32)?;
        let norm_res = normalize_param(options.resolution.as_deref(), "分辨率档位", 64)?;
        let (profile, active_model) = resolve_media_model(
            &self.services,
            cap,
            options.service_id.as_deref(),
            options.model.as_deref(),
        )?;
        let model_override = (!active_model.is_empty()).then(|| active_model.clone());
        let split_last = cap == Capability::FirstLastFrame && originals.len() == 2;
        let extras = RequestExtras {
            model_override,
            aspect_ratio: norm_ratio.clone(),
            resolution: norm_res.clone(),
            generate_audio: options.generate_audio,
            last_frame: split_last.then(Vec::new),
            ..RequestExtras::default()
        };
        let text = self.media_prompt(
            id,
            prompt,
            &options.text_reference_ids,
            &ids,
            profile.driver,
        )?;
        generation::validate_inputs_with(
            profile,
            cap,
            &text.wire,
            if split_last { 1 } else { originals.len() },
            options.size,
            options.seconds,
            Some(&extras),
        )?;
        let mut normalized = options;
        normalized.aspect_ratio = norm_ratio;
        normalized.resolution = norm_res;
        Ok(Plan {
            node: id,
            profile: profile.clone(),
            active_model,
            capability: cap,
            originals,
            prior: n.image.clone(),
            previous_prompt: n.prompt.clone(),
            prompt: prompt.into(),
            wire_prompt: text.wire,
            frozen: None,
            text_reference_chars: text.source_chars,
            options: normalized,
        })
    }
    pub fn generation_plan(
        &self,
        id: Id,
        kind: Kind,
        prompt: &str,
        options: Options,
    ) -> Result<Estimate> {
        self.plan(id, kind, prompt, options)?.estimate()
    }
}

impl Plan {
    pub(crate) fn estimate(&self) -> Result<Estimate> {
        let p = self;
        let size = p.options.size.or(p.profile.size);
        let seconds = if p.capability.video() {
            p.options.seconds.or(p.profile.seconds)
        } else {
            None
        };
        let estimate = quote_for(
            &p.profile,
            &p.active_model,
            p.capability,
            p.options.aspect_ratio.as_deref(),
            p.options.resolution.as_deref(),
            seconds,
            p.options.generate_audio,
            p.originals.len(),
            false,
        )?;
        let charge = if estimate.is_some() {
            "预估费用仅供参考，由外部服务实际计费，停止接收可能仍会计费"
        } else {
            "由外部服务计费，拍嗒无法预估金额"
        };
        Ok(Estimate {
            node_id: p.node,
            capability: p.capability,
            service_id: p.profile.id.clone(),
            model: (!p.active_model.is_empty()).then(|| p.active_model.clone()),
            reference_ids: p.originals.iter().map(|(id, _)| *id).collect(),
            text_reference_ids: p.options.text_reference_ids.clone(),
            text_reference_chars: p.text_reference_chars,
            size,
            seconds,
            aspect_ratio: p.options.aspect_ratio.clone(),
            resolution: p.options.resolution.clone(),
            generate_audio: p.options.generate_audio,
            estimate,
            charge,
        })
    }
}

impl Session {
    /// Preview the exact original file or projected texture that a masked
    /// operation will share. Only public service/model metadata leaves the session.
    pub fn picture_plan(
        &self,
        id: Id,
        cap: Capability,
        prompt: &str,
        service_id: Option<&str>,
    ) -> Result<Estimate> {
        self.picture_plan_with_model(id, cap, prompt, service_id, None)
    }

    /// Variant of [`Session::picture_plan`] that validates an explicit model ID
    /// against `Profile::select_model` and quotes that exact model.
    pub fn picture_plan_with_model(
        &self,
        id: Id,
        cap: Capability,
        prompt: &str,
        service_id: Option<&str>,
        model_id: Option<&str>,
    ) -> Result<Estimate> {
        if !cap.mask() {
            return Err("请指定局部重绘或全景扩展".into());
        }
        let n = self.node(id)?;
        let path = n.image.as_ref().ok_or("此操作需要原图")?;
        if n.camera().is_some() {
            return Err("请使用普通图片作为原图".into());
        }
        let file = self.root.join(path);
        if !file.is_file() {
            return Err("原图缺失".into());
        }
        let (profile, active_model) =
            resolve_media_model(&self.services, cap, service_id, model_id)?;
        let size = if cap == Capability::Panorama {
            profile.size.unwrap_or(Dimensions {
                width: 2048,
                height: 1024,
            })
        } else {
            let (width, height) = ImageReader::open(file)
                .and_then(|r| r.with_guessed_format())
                .map_err(|_| "原图不可读")?
                .into_dimensions()
                .map_err(|_| "原图尺寸不可读")?;
            Dimensions { width, height }
        };
        let prompt = if cap == Capability::Panorama {
            crate::imagery::panorama_prompt(prompt)
        } else {
            prompt.to_owned()
        };
        let model_override = (!active_model.is_empty()).then(|| active_model.clone());
        let extras = model_override.as_ref().map(|m| RequestExtras {
            model_override: Some(m.clone()),
            ..RequestExtras::default()
        });
        generation::validate_inputs_with(
            profile,
            cap,
            &prompt,
            1,
            Some(size),
            None,
            extras.as_ref(),
        )?;
        let estimate = quote_for(profile, &active_model, cap, None, None, None, None, 1, true)?;
        let charge = if estimate.is_some() {
            "会发送图片和蒙版。预估费用仅供参考，由外部服务实际计费，停止接收可能仍会计费"
        } else {
            "会发送图片和蒙版。由外部服务计费，拍嗒无法预估金额"
        };
        Ok(Estimate {
            node_id: id,
            capability: cap,
            service_id: profile.id.clone(),
            model: model_override,
            reference_ids: vec![id],
            text_reference_ids: vec![],
            text_reference_chars: 0,
            size: Some(size),
            seconds: None,
            aspect_ratio: None,
            resolution: None,
            generate_audio: None,
            estimate,
            charge,
        })
    }

    pub(crate) fn publish_generation(
        &mut self,
        data: Generated,
    ) -> Result<(Id, Option<Id>, &'static str)> {
        let Some(current) = self.board.get(data.node) else {
            return Err("原节点已删除，结果文件保留在项目内".into());
        };
        if current.image != data.prior
            || data.originals.iter().any(|(id, file)| {
                self.board.get(*id).and_then(reference_image).as_ref() != Some(file)
            })
        {
            return Err("原图或参考已改变，结果保存在项目素材中，未覆盖画布".into());
        }
        let before = current.clone();
        let id = data.node;
        match data.media {
            Returned::Video(mut clip) => {
                let take = clip.id;
                clip.prompt = Some(data.prompt);
                clip.generation = Some(data.origin);
                let mut n = before.clone();
                if n.roll.is_empty() {
                    let a = clip.width as f32 / clip.height as f32;
                    let w = 426_f32.min(430. * a);
                    n.size = [w, w / a];
                }
                self.jobs.ready_posters.push(clip.file.clone());
                if !n.roll.receive(clip) {
                    return Err("回片已登记".into());
                }
                self.board.put(n);
                self.record(Change::Replace(Box::new(before)));
                Ok((id, Some(take), "新候选已加入，保留当前选片"))
            }
            Returned::Image(file, size) => {
                let dest = if before.image.is_none() {
                    id
                } else {
                    let pos = self.beside(id, size)?;
                    let sibling = self.board.add(Kind::Image, pos, "生成结果");
                    self.board.connect(id, sibling);
                    self.inherit_text_links(id, sibling, &data.origin.text_reference_ids);
                    for (source, _) in &data.originals {
                        if *source != id {
                            self.board.connect(*source, sibling);
                        }
                    }
                    sibling
                };
                let mut n = self.node(dest)?.clone();
                n.size = size;
                n.image = Some(file);
                n.recipe = None;
                n.generation = Some(data.origin);
                if dest != id || n.prompt == data.previous_prompt {
                    n.prompt = data.prompt;
                }
                self.board.put(n);
                if dest != id {
                    self.record(Change::Remove(vec![dest]));
                    if self.selected.as_slice() == [id] {
                        self.selected = vec![dest];
                    }
                } else {
                    self.record(Change::Replace(Box::new(before)));
                }
                Ok((dest, None, "生成图片已保存"))
            }
        }
    }

    pub(crate) fn publish_recovered(
        &mut self,
        data: Generated,
        attach_as_new: bool,
    ) -> Result<(Id, Option<Id>, &'static str)> {
        if !attach_as_new {
            let Some(current) = self.board.get(data.node) else {
                return Err("原节点已删除，请使用「作为新节点导入」挂接结果".into());
            };
            let kind_matches = matches!(
                (&data.media, current.kind),
                (Returned::Video(_), Kind::Video) | (Returned::Image(..), Kind::Image)
            );
            if !kind_matches {
                return Err("原节点类型已变更，请使用「作为新节点导入」挂接结果".into());
            }
            if current.image != data.prior
                || data.originals.iter().any(|(id, file)| {
                    self.board.get(*id).and_then(reference_image).as_ref() != Some(file)
                })
            {
                return Err("原图或参考已改变，请使用「作为新节点导入」挂接结果".into());
            }
            return self.publish_generation(data);
        }
        let (kind, size) = match &data.media {
            Returned::Video(clip) => {
                let aspect = clip.width as f32 / clip.height as f32;
                let w = 426_f32.min(430. * aspect);
                (Kind::Video, [w, w / aspect])
            }
            Returned::Image(_, sz) => (Kind::Image, *sz),
        };
        let pos = self.beside(data.node, size).unwrap_or_else(|_| {
            self.centered_placement(
                kind,
                self.board.view.world(self.viewport.center()),
                "恢复结果",
            )
            .0
        });
        let new_id = self.board.add(kind, pos, "恢复结果");
        let intact = self.inherit_text_links(data.node, new_id, &data.origin.text_reference_ids);
        let mut n = self.node(new_id)?.clone();
        n.size = size;
        n.prompt = data.prompt;
        let take_id = match data.media {
            Returned::Video(mut clip) => {
                let take = clip.id;
                clip.prompt = Some(n.prompt.clone());
                clip.generation = Some(data.origin);
                self.jobs.ready_posters.push(clip.file.clone());
                n.roll.receive(clip);
                Some(take)
            }
            Returned::Image(file, _) => {
                n.image = Some(file);
                n.recipe = None;
                n.generation = Some(data.origin);
                None
            }
        };
        self.board.put(n);
        self.record(Change::Remove(vec![new_id]));
        let message = if intact {
            "已作为新节点导入恢复结果"
        } else {
            "已导入恢复结果，未重连已断开或不在此画布的文字来源"
        };
        Ok((new_id, take_id, message))
    }
}

pub(crate) fn cleanup_returned(root: &Path, media_probe: std::result::Result<PathBuf, PathBuf>) {
    match media_probe {
        Ok(rel) => {
            let path = root.join(rel);
            for f in [
                path.with_extension("poster.png"),
                path.with_extension("preview.mp4"),
                path,
            ] {
                let _ = fs::remove_file(f);
            }
        }
        Err(rel) => {
            let _ = fs::remove_file(root.join(rel));
        }
    }
}

pub(crate) fn materialize_media(
    root: &Path,
    cap: Capability,
    bytes: &[u8],
    take: Id,
    stop: &AtomicBool,
) -> Result<Returned> {
    imagery::check(stop)?;
    if cap.video() {
        Ok(Returned::Video(video(root, bytes, take, stop)?))
    } else {
        let img = decode(bytes)?;
        let size = imagery::display_size(img.width(), img.height(), 300.);
        let rel = Path::new(MEDIA).join(format!("generated-{}.png", uid()));
        imagery::write(DynamicImage::ImageRgba8(img), &root.join(&rel))?;
        Ok(Returned::Image(rel, size))
    }
}

pub(crate) fn encode(image: &RgbaImage) -> Result<Vec<u8>> {
    let mut data = Cursor::new(Vec::new());
    image
        .write_to(&mut data, ImageFormat::Png)
        .map_err(|_| "参考图编码失败")?;
    Ok(data.into_inner())
}
fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    let decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "无法识别输出图片")?
        .into_decoder()
        .map_err(|_| "服务返回的内容不是有效图片")?;
    let (w, h) = decoder.dimensions();
    Dimensions {
        width: w,
        height: h,
    }
    .checked()?;
    if decoder.total_bytes() > 192 * 1024 * 1024 {
        return Err("输出图片超出内存限制".into());
    }
    DynamicImage::from_decoder(decoder)
        .map(|x| x.into_rgba8())
        .map_err(|_| "服务输出的图片已损坏".into())
}
fn video(root: &Path, bytes: &[u8], take: Id, stop: &AtomicBool) -> Result<Clip> {
    media::check_helpers()?;
    let ext = if bytes.get(..4) == Some(&[0x1a, 0x45, 0xdf, 0xa3]) {
        "mkv"
    } else if bytes.get(4..8) == Some(b"ftyp")
        || bytes.get(4..8) == Some(b"moov")
        || bytes.get(4..8) == Some(b"mdat")
    {
        "mp4"
    } else {
        return Err("外部服务未返回 MP4、MOV、MKV 或 WebM 视频".into());
    };
    let rel = Path::new(MEDIA).join(format!("take-{take}.{ext}"));
    let path = root.join(&rel);
    let mut out = File::create_new(&path).map_err(|_| "无法在项目中创建视频文件")?;
    let result = out
        .write_all(bytes)
        .and_then(|_| out.sync_all())
        .map_err(|_| "视频写入失败".to_string());
    drop(out);
    let clip = result
        .and_then(|_| imagery::check(stop))
        .and_then(|_| media::inspect_video(root, rel, take))
        .and_then(|c| {
            imagery::check(stop)?;
            Ok(c)
        });
    if clip.is_err() {
        for f in [
            path.with_extension("poster.png"),
            path.with_extension("preview.mp4"),
            path,
        ] {
            let _ = fs::remove_file(f);
        }
    }
    clip
}
impl Plan {
    pub(crate) fn seed_for(&self, take: Id) -> Option<u32> {
        self.options.seed.or_else(|| {
            (self.profile.driver != generation::Driver::Openai)
                .then_some((take % 2_147_483_647) as u32)
        })
    }

    pub(crate) fn request_key(&self, root: &Path, seed: Option<u32>) -> Result<String> {
        if let Some(blobs) = &self.frozen {
            return Ok(self.key_for(seed, blobs));
        }
        let mut blobs = Vec::with_capacity(self.originals.len());
        let mut total = 0u64;
        for (_, rel) in &self.originals {
            let path = root.join(rel);
            let md = fs::metadata(&path).map_err(|_| "参考图片缺失，未提交")?;
            total = total.saturating_add(md.len());
            if total > 96 * 1024 * 1024 {
                return Err("参考图合计超过 96 MiB，请减少参考".into());
            }
            if md.len() <= 16 * 1024 * 1024 {
                blobs.push(fs::read(&path).map_err(|_| "参考图片不可读，未提交")?);
            } else {
                let sig = format!("{}:{}", rel.to_string_lossy(), md.len());
                blobs.push(sig.into_bytes());
            }
        }
        Ok(self.key_for(seed, &blobs))
    }

    fn key_for(&self, seed: Option<u32>, blobs: &[Vec<u8>]) -> String {
        generation::idempotency_key_with_extras(
            &self.profile.id,
            &self.active_model,
            self.capability,
            &self.wire_prompt,
            self.options.size.or(self.profile.size),
            self.options.seconds.or(self.profile.seconds),
            seed,
            blobs,
            self.options.aspect_ratio.as_deref(),
            self.options.resolution.as_deref(),
            self.options.generate_audio,
        )
    }

    pub fn run(
        self,
        root: &Path,
        take: Id,
        seed: Option<u32>,
        idem_key: String,
        stop: &AtomicBool,
        observer: &Observer<'_>,
    ) -> Result<Generated> {
        if self.capability.video() {
            media::check_helpers()?;
        }
        let mut images = vec![];
        let mut total = 0usize;
        for (index, (_, file)) in self.originals.iter().enumerate() {
            imagery::check(stop)?;
            let rgba = match &self.frozen {
                Some(files) => imagery::load_bytes(files.get(index).ok_or("审核的参考图不完整")?)?,
                None => imagery::load(&root.join(file))?,
            };
            let image = encode(&rgba)?;
            total += image.len();
            if total > 96 * 1024 * 1024 {
                return Err("参考图合计超过 96 MiB，请减少参考".into());
            }
            images.push(image);
        }
        let model_override =
            (!self.active_model.trim().is_empty()).then(|| self.active_model.clone());
        let last_frame = if self.capability == Capability::FirstLastFrame && images.len() == 2 {
            images.pop()
        } else {
            None
        };
        let extras = RequestExtras {
            model_override: model_override.clone(),
            aspect_ratio: self.options.aspect_ratio.clone(),
            resolution: self.options.resolution.clone(),
            generate_audio: self.options.generate_audio,
            last_frame,
            idempotency_key: Some(idem_key),
        };
        let input = Input {
            capability: self.capability,
            prompt: self.wire_prompt,
            images,
            mask: None,
            seed,
            seconds: if self.capability.video() {
                self.options.seconds.or(self.profile.seconds)
            } else {
                None
            },
            dimensions: self.options.size,
        };
        let prepare = |receipt: &generation::Receipt| {
            crate::jobs::journal::ownership::prepare(root, take, receipt);
        };
        let bytes = generation::generate_with_local_receipt(
            &self.profile,
            input,
            Some(&extras),
            stop,
            observer,
            if self.frozen.is_some() {
                Some(&prepare)
            } else {
                None
            },
        )
        .map_err(|e| e.message)?;
        let media = materialize_media(root, self.capability, &bytes, take, stop)?;
        let origin = Origin {
            service_id: self.profile.id,
            model: model_override,
            capability: self.capability,
            seed,
            references: self.originals.iter().map(|(i, _)| *i).collect(),
            text_reference_ids: self.options.text_reference_ids,
        };
        Ok(Generated {
            node: self.node,
            originals: self.originals,
            prior: self.prior,
            previous_prompt: self.previous_prompt,
            origin,
            prompt: self.prompt,
            media,
        })
    }
}

pub(crate) fn remote_edit(
    profile: &Profile,
    model: Option<&str>,
    (source, mask): (&RgbaImage, &image::GrayImage),
    capability: Capability,
    prompt: &str,
    seed: u32,
    stop: &AtomicBool,
    observer: &Observer<'_>,
) -> Result<RgbaImage> {
    // White edits for luminance workflows. A transparent alpha channel marks
    // the same pixels for APIs expecting a transparency mask.
    let rgba = RgbaImage::from_fn(mask.width(), mask.height(), |x, y| {
        let v = mask.get_pixel(x, y)[0];
        image::Rgba([v, v, v, 255 - v])
    });
    let extras = model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|m| RequestExtras {
            model_override: Some(m.to_owned()),
            ..RequestExtras::default()
        });
    let bytes = generation::generate_with(
        profile,
        Input {
            capability,
            prompt: prompt.into(),
            dimensions: Some(Dimensions {
                width: source.width(),
                height: source.height(),
            }),
            seconds: None,
            seed: Some(seed),
            images: vec![encode(source)?],
            mask: Some(encode(&rgba)?),
        },
        extras.as_ref(),
        stop,
        observer,
    )
    .map_err(|e| e.message)?;
    let output = decode(&bytes)?;
    if output.dimensions() != source.dimensions() {
        if u64::from(output.width()) * u64::from(source.height())
            != u64::from(source.width()) * u64::from(output.height())
        {
            return Err("返回画幅比例与输入不同，未覆盖原图".into());
        }
        return Ok(image::imageops::resize(
            &output,
            source.width(),
            source.height(),
            image::imageops::FilterType::CatmullRom,
        ));
    }
    Ok(output)
}
