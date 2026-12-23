//! Snapshot project inputs before dispatch. Adapters never see a filesystem path.
//! Returned bytes pass through the same validation as imported media.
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
    pub references: Option<Vec<Id>>,
    pub size: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub seed: Option<u32>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub service_id: String,
    pub capability: Capability,
    pub references: Vec<Id>,
    pub seed: Option<u32>,
}
pub(crate) struct Plan {
    pub node: Id,
    pub profile: Profile,
    pub capability: Capability,
    pub prompt: String,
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
#[derive(Clone, Serialize)]
pub struct Estimate {
    pub node_id: Id,
    pub capability: Capability,
    pub service_id: String,
    pub reference_ids: Vec<Id>,
    pub size: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub charge: &'static str,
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
        for i in ids {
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
        let cap = capability(kind, !originals.is_empty())?;
        let profile = self.services.resolve(cap, options.service_id.as_deref())?;
        generation::validate_inputs_with(
            profile,
            cap,
            prompt,
            originals.len(),
            options.size,
            options.seconds,
            None,
        )?;
        Ok(Plan {
            node: id,
            profile: profile.clone(),
            capability: cap,
            originals,
            prior: n.image.clone(),
            previous_prompt: n.prompt.clone(),
            prompt: prompt.into(),
            options,
        })
    }
    pub fn generation_plan(
        &self,
        id: Id,
        kind: Kind,
        prompt: &str,
        options: Options,
    ) -> Result<Estimate> {
        let p = self.plan(id, kind, prompt, options)?;
        Ok(Estimate {
            node_id: id,
            capability: p.capability,
            service_id: p.profile.id,
            reference_ids: p.originals.iter().map(|(id, _)| *id).collect(),
            size: p.options.size.or(p.profile.size),
            seconds: if p.capability.video() {
                p.options.seconds.or(p.profile.seconds)
            } else {
                None
            },
            charge: "由外部服务计费，拍嗒无法预估金额",
        })
    }

    /// Preview the exact original file or projected texture that a masked
    /// operation will share. Only the public service ID leaves the session.
    pub fn picture_plan(
        &self,
        id: Id,
        cap: Capability,
        prompt: &str,
        service_id: Option<&str>,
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
        let profile = self.services.resolve(cap, service_id)?;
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
        generation::validate_inputs(profile, cap, &prompt, 1, Some(size), None)?;
        Ok(Estimate {
            node_id: id,
            capability: cap,
            service_id: profile.id.clone(),
            reference_ids: vec![id],
            size: Some(size),
            seconds: None,
            charge: "会发送图片和蒙版。由外部服务计费，拍嗒无法预估金额",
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
            || data
                .originals
                .iter()
                .any(|(id, file)| self.board.get(*id).and_then(|n| n.image.as_ref()) != Some(file))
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
    pub fn run(
        self,
        root: &Path,
        take: Id,
        stop: &AtomicBool,
        observer: &Observer<'_>,
    ) -> Result<Generated> {
        if self.capability.video() {
            media::check_helpers()?;
        }
        let mut images = vec![];
        let mut total = 0usize;
        for (_, file) in &self.originals {
            imagery::check(stop)?;
            let image = encode(&imagery::load(&root.join(file))?)?;
            total += image.len();
            if total > 96 * 1024 * 1024 {
                return Err("参考图合计超过 96 MiB，请减少参考".into());
            }
            images.push(image);
        }
        let seed = self.options.seed.or_else(|| {
            (self.profile.driver != generation::Driver::Openai)
                .then_some((take % 2_147_483_647) as u32)
        });
        let extras = RequestExtras {
            model_override: (!self.profile.model.trim().is_empty())
                .then(|| self.profile.model.clone()),
            idempotency_key: Some(generation::idempotency_key(
                &self.profile.id,
                &self.profile.model,
                self.capability,
                &self.prompt,
                self.options.size.or(self.profile.size),
                self.options.seconds.or(self.profile.seconds),
                seed,
                &images,
            )),
            ..RequestExtras::default()
        };
        let input = Input {
            capability: self.capability,
            prompt: self.prompt.clone(),
            images,
            mask: None,
            seed,
            seconds: self.options.seconds,
            dimensions: self.options.size,
        };
        let bytes = generation::generate_with(&self.profile, input, Some(&extras), stop, observer)
            .map_err(|e| e.message)?;
        imagery::check(stop)?;
        let media = if self.capability.video() {
            Returned::Video(video(root, &bytes, take, stop)?)
        } else {
            let img = decode(&bytes)?;
            let size = imagery::display_size(img.width(), img.height(), 300.);
            let rel = Path::new(MEDIA).join(format!("generated-{}.png", uid()));
            imagery::write(DynamicImage::ImageRgba8(img), &root.join(&rel))?;
            Returned::Image(rel, size)
        };
        let origin = Origin {
            service_id: self.profile.id,
            capability: self.capability,
            seed,
            references: self.originals.iter().map(|(i, _)| *i).collect(),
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
    let bytes = generation::generate(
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
        stop,
        observer,
    )?;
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
