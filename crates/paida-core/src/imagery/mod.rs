//! Image tools consume project assets and publish new immutable PNGs.
use crate::generation::{Capability, Observer, Profile, Progress};
pub mod mask;
pub mod panorama;
use crate::{
    project::{self, MEDIA},
    session::Result,
};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader,
    imageops::{self, FilterType},
};
pub use mask::Stroke;
pub use panorama::Lens;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Edit {
    Tint,
    Blur,
    Inpaint,
    Mask,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Existing,
    Frame,
    Extend,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum Aspect {
    #[default]
    Wide,
    Vertical,
    Square,
}
impl Aspect {
    pub fn size(self) -> [u32; 2] {
        match self {
            Self::Wide => [1920, 1080],
            Self::Vertical => [1080, 1920],
            Self::Square => [1440, 1440],
        }
    }
    pub fn ratio(self) -> f32 {
        let [w, h] = self.size();
        w as f32 / h as f32
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Recipe {
    #[serde(with = "crate::project::paths")]
    pub source: PathBuf,
    #[serde(flatten)]
    pub operation: Operation,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Operation {
    Retouch {
        #[serde(with = "crate::project::paths")]
        mask: PathBuf,
        mode: Edit,
        color: [u8; 3],
        amount: f32,
        seed: u32,
    },
    Scene {
        method: Method,
        placement: Lens,
        camera: Lens,
        seed: u32,
    },
    Photo {
        camera: Lens,
        aspect: Aspect,
    },
    StageShot {
        stage_node_id: u64,
        stage_id: String,
        snapshot_id: String,
        camera_id: String,
    },
}
impl Recipe {
    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.source).chain(match &self.operation {
            Operation::Retouch { mask, .. } => Some(mask),
            _ => None,
        })
    }
    pub fn lens(&self) -> Option<Lens> {
        if let Operation::Scene { camera, .. } = self.operation {
            Some(camera)
        } else {
            None
        }
    }
    pub fn valid(&self) -> bool {
        match &self.operation {
            Operation::Scene {
                placement, camera, ..
            } => placement.checked().is_ok() && camera.checked().is_ok(),
            Operation::Photo { camera, .. } => camera.checked().is_ok(),
            Operation::Retouch { amount, .. } => (0.0..=1.).contains(amount),
            Operation::StageShot {
                stage_id,
                snapshot_id,
                camera_id,
                ..
            } => {
                crate::stage::is_safe_stage_id(stage_id)
                    && crate::stage::is_safe_stage_id(snapshot_id)
                    && !camera_id.is_empty()
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum Work {
    Retouch {
        mode: Edit,
        strokes: Vec<Stroke>,
        base: Option<PathBuf>,
        color: [u8; 3],
        amount: f32,
    },
    Scene {
        method: Method,
        placement: Lens,
    },
    Photo {
        camera: Lens,
        aspect: Aspect,
    },
}
impl Work {
    pub fn service_capability(&self) -> Option<Capability> {
        match self {
            Self::Retouch {
                mode: Edit::Inpaint,
                ..
            } => Some(Capability::Inpaint),
            Self::Scene {
                method: Method::Extend,
                ..
            } => Some(Capability::Panorama),
            _ => None,
        }
    }
    pub fn title(&self) -> &'static str {
        match self {
            Self::Retouch {
                mode: Edit::Mask, ..
            } => "蒙版",
            Self::Retouch {
                mode: Edit::Blur, ..
            } => "局部柔焦",
            Self::Retouch {
                mode: Edit::Tint, ..
            } => "局部调色",
            Self::Retouch {
                mode: Edit::Inpaint,
                ..
            } => "局部重绘",
            Self::Scene {
                method: Method::Frame,
                ..
            } => "3D 场景 · 构图",
            Self::Scene { .. } => "3D 场景 · 全景",
            Self::Photo { .. } => "取景照片",
        }
    }
}

pub struct Output {
    pub image: PathBuf,
    pub recipe: Recipe,
    pub size: [f32; 2],
    pub title: &'static str,
    pub prompt: String,
}

pub fn load(file: &Path) -> Result<RgbaImage> {
    if fs::metadata(file).is_ok_and(|m| m.len() > 128 * 1024 * 1024) {
        return Err("图片文件超过 128 MiB".into());
    }
    let reader = ImageReader::open(file).map_err(|_| "图片不存在或无法读取")?;
    read_image(reader)
}

pub(crate) fn load_bytes(bytes: &[u8]) -> Result<RgbaImage> {
    read_image(ImageReader::new(std::io::Cursor::new(bytes)))
}

fn read_image<R: std::io::BufRead + std::io::Seek>(reader: ImageReader<R>) -> Result<RgbaImage> {
    let reader = reader.with_guessed_format().map_err(|_| "不支持这张图片")?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| "无法读取图片，请使用 PNG、JPEG 或 WebP")?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || w.max(h) > 16384
        || u64::from(w) * u64::from(h) > 36_000_000
        || decoder.total_bytes() > 192 * 1024 * 1024
    {
        return Err("图片尺寸过大，请缩小到 3600 万像素以内".into());
    }
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| "图片数据损坏")?;
    image.apply_orientation(orientation);
    Ok(image.into_rgba8())
}
pub fn display_size(w: u32, h: u32, max: f32) -> [f32; 2] {
    let scale = max / w.max(h) as f32;
    [(w as f32 * scale).max(1.), (h as f32 * scale).max(1.)]
}

pub fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        Err("已停止，原图保留".into())
    } else {
        Ok(())
    }
}
pub fn write(image: DynamicImage, path: &Path) -> Result<()> {
    let file = File::create_new(path).map_err(|e| e.to_string())?;
    let mut out = BufWriter::new(file);
    let result = image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| e.to_string())
        .and_then(|_| out.flush().map_err(|e| e.to_string()));
    if result.is_err() {
        drop(out);
        let _ = fs::remove_file(path);
    }
    result
}

pub struct Request {
    pub source: PathBuf,
    pub prompt: String,
    pub seed: u32,
    pub work: Work,
    pub profile: Option<Profile>,
    pub model: Option<String>,
}
impl Request {
    pub fn run(self, root: &Path, stop: &AtomicBool, observer: &Observer<'_>) -> Result<Output> {
        let progress = |stage| {
            observer(Progress {
                stage,
                ..Progress::default()
            })
        };
        check(stop)?;
        let mut src = load(&root.join(&self.source))?;
        let (w, h) = src.dimensions();
        let name = format!("image-{}", project::uid());
        let file = |suffix: &str| Path::new(MEDIA).join(format!("{name}{suffix}.png"));
        let seed = self.seed;
        let title = self.work.title();
        let mut stored_mask = None;
        let (out, operation) = match self.work {
            Work::Retouch {
                mode,
                strokes,
                base,
                color,
                amount,
            } => {
                if !(0.0..=1.).contains(&amount) {
                    return Err("强度需要在 0 和 1 之间".into());
                }
                let initial = match base {
                    None => GrayImage::new(w, h),
                    Some(m) => DynamicImage::ImageRgba8(load(&root.join(m))?).into_luma8(),
                };
                let mask = mask::render(w, h, &strokes, initial)?;
                let rel = if mode == Edit::Mask {
                    file("")
                } else {
                    file(".mask")
                };
                let operation = Operation::Retouch {
                    mask: rel.clone(),
                    mode,
                    color,
                    amount,
                    seed,
                };
                check(stop)?;
                match mode {
                    Edit::Mask => (DynamicImage::ImageLuma8(mask), operation),
                    _ => {
                        match mode {
                            Edit::Tint => {
                                for (p, m) in src.pixels_mut().zip(mask.pixels()) {
                                    if m[0] != 0 {
                                        let rgb = mask::tint(
                                            [p[0], p[1], p[2]],
                                            color,
                                            amount * m[0] as f32 / 255.,
                                        );
                                        p.0[..3].copy_from_slice(&rgb);
                                    }
                                }
                            }
                            Edit::Blur => {
                                let blurred = imageops::fast_blur(
                                    &src,
                                    (w.min(h) as f32 * 0.022).clamp(3., 64.),
                                );
                                mask::composite(&mut src, &mask, &blurred, 0, 0, amount);
                            }
                            Edit::Inpaint => {
                                progress("正在局部重绘");
                                let patch = crate::render::remote_edit(
                                    self.profile.as_ref().ok_or("请先配置局部重绘服务")?,
                                    self.model.as_deref(),
                                    (&src, &mask),
                                    Capability::Inpaint,
                                    &self.prompt,
                                    seed,
                                    stop,
                                    observer,
                                )?;
                                let soft = mask::feather(&mask);
                                mask::composite(&mut src, &soft, &patch, 0, 0, amount);
                            }
                            Edit::Mask => unreachable!(),
                        }
                        stored_mask = Some((rel, mask));
                        (DynamicImage::ImageRgba8(src), operation)
                    }
                }
            }
            Work::Scene { method, placement } => {
                let placement = placement.checked()?;
                let camera = if method == Method::Existing {
                    Lens::default()
                } else {
                    Lens {
                        fov: placement.fov.min(115.),
                        ..placement
                    }
                };
                let op = Operation::Scene {
                    method,
                    placement,
                    camera,
                    seed,
                };
                match method {
                    Method::Existing => {
                        if w != h * 2 {
                            return Err(
                                "已有全景需为 2∶1 等距柱状图片，普通照片请选择构图或 AI 扩景"
                                    .into(),
                            );
                        }
                        return Ok(Output {
                            image: self.source.clone(),
                            recipe: Recipe {
                                source: self.source,
                                operation: op,
                            },
                            title,
                            size: [384., 216.],
                            prompt: self.prompt,
                        });
                    }
                    Method::Frame => {
                        let (frame, _) = panorama::place(&src, placement, 2048, true);
                        (DynamicImage::ImageRgba8(frame), op)
                    }
                    Method::Extend => {
                        let service = self.profile.as_ref().ok_or("请先配置全景扩展服务")?;
                        let width = service.size.map_or(2048, |s| s.width);
                        if !(256..=8192).contains(&width)
                            || !width.is_multiple_of(2)
                            || service.size.is_some_and(|v| v.height != width / 2)
                        {
                            return Err("全景服务需要 2∶1 画幅，宽度 256 到 8192 像素".into());
                        }
                        progress("准备全景选区");
                        let (seed_image, unknown) = panorama::place(&src, placement, width, false);
                        let prompt = panorama_prompt(&self.prompt);
                        let mut texture = crate::render::remote_edit(
                            service,
                            self.model.as_deref(),
                            (&seed_image, &unknown),
                            Capability::Panorama,
                            &prompt,
                            seed,
                            stop,
                            observer,
                        )?;
                        check(stop)?;
                        panorama::blend_original(&mut texture, &src, placement);
                        panorama::finish(&mut texture);
                        (DynamicImage::ImageRgba8(texture), op)
                    }
                }
            }
            Work::Photo { camera, aspect } => {
                let camera = camera.checked()?;
                if w != h * 2 {
                    return Err("场景纹理尺寸无效".into());
                }
                let [width, height] = aspect.size();
                let shot = panorama::project(&src, camera, width, height);
                (
                    DynamicImage::ImageRgba8(shot),
                    Operation::Photo { camera, aspect },
                )
            }
        };
        check(stop)?;
        progress("保存到画布");
        let size = if matches!(operation, Operation::Scene { .. }) {
            [384., 216.]
        } else {
            display_size(out.width(), out.height(), 300.)
        };
        let image = file("");
        if let Some((path, mask)) = &stored_mask {
            write(DynamicImage::ImageLuma8(mask.clone()), &root.join(path))?;
        }
        if let Err(e) = write(out, &root.join(&image)) {
            if let Some((path, _)) = stored_mask {
                let _ = fs::remove_file(root.join(path));
            }
            return Err(e);
        }
        if let Err(e) = check(stop) {
            let _ = fs::remove_file(root.join(&image));
            if let Some((path, _)) = stored_mask {
                let _ = fs::remove_file(root.join(path));
            }
            return Err(e);
        }
        Ok(Output {
            image,
            recipe: Recipe {
                source: self.source,
                operation,
            },
            size,
            title,
            prompt: self.prompt,
        })
    }
}

pub(crate) fn panorama_prompt(extra: &str) -> String {
    format!(
        "Create a seamless 360 degree equirectangular panorama. Extend the visible environment into the masked area, preserving the unmasked region and matching the left and right edges. {extra}"
    )
}

pub fn small(src: &RgbaImage, max: u32) -> RgbaImage {
    if src.width().max(src.height()) <= max {
        return src.clone();
    }
    let [w, h] = display_size(src.width(), src.height(), max as f32);
    imageops::resize(
        src,
        w.round() as u32,
        h.round() as u32,
        FilterType::Triangle,
    )
}

pub use image::{GrayImage, RgbaImage};
pub fn blur_preview(image: &RgbaImage) -> RgbaImage {
    imageops::fast_blur(
        image,
        (image.width().min(image.height()) as f32 * 0.022).clamp(3., 64.),
    )
}
