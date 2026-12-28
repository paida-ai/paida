//! Plan remote inpainting and panorama extension with the same model router as
//! other shots. A plan owns the exact image bytes inspected before dispatch.
use super::{
    CreationMedia, CreationRequest, Estimate, Origin, ShotParameters, WorkflowTrace, decode,
    encode, quote_for, resolve_media_model,
};
use crate::{
    Session,
    canvas::Id,
    generation::{self, Capability, Dimensions, Driver, Observer, Profile, RequestExtras},
    imagery,
    session::Result,
    stage::{check_safe_existing_file, read_bounded},
};
use image::{GrayImage, ImageDecoder, ImageReader, RgbaImage, metadata::Orientation};
use std::{io::Cursor, path::Path, sync::atomic::AtomicBool};

#[derive(Default, Clone, Copy)]
pub struct PictureOptions<'a> {
    pub service_id: Option<&'a str>,
    pub model: Option<&'a str>,
    pub seed: Option<u32>,
    pub if_input_fingerprint: Option<&'a str>,
}

struct PicturePlan<'a> {
    profile: &'a Profile,
    source: Vec<u8>,
    digest: String,
    estimate: Estimate,
    request: CreationRequest,
    extras: RequestExtras,
}

/// The worker only receives a validated request and its selected adapter.
pub(crate) struct ApprovedPicture {
    pub source: Vec<u8>,
    pub origin: Origin,
    profile: Profile,
    request: CreationRequest,
    extras: RequestExtras,
}

pub(crate) fn picture_bytes(root: &Path, relative: &Path) -> Result<Vec<u8>> {
    let source = check_safe_existing_file(root, relative)?.ok_or("图片缺失，请重新选择")?;
    read_bounded(&source, 128 * 1024 * 1024)
}

fn image_size(bytes: &[u8]) -> Result<Dimensions> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "原图不可读")?
        .into_decoder()
        .map_err(|_| "原图尺寸不可读")?;
    let (mut width, mut height) = reader.dimensions();
    // Keep the reviewed dimensions consistent with imagery::load_bytes.
    if matches!(
        reader.orientation().map_err(|_| "原图方向不可读")?,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    ) {
        std::mem::swap(&mut width, &mut height);
    }
    Ok(Dimensions { width, height })
}

fn projection_size(profile: &Profile, model: Option<String>) -> Result<Dimensions> {
    let defaults = RequestExtras {
        model_override: model,
        ..Default::default()
    };
    let plan = generation::resolve_plan(profile, Capability::Panorama, 1, None, None, &defaults)?;
    let size = plan
        .and_then(|p| p.dimensions)
        .or(profile.size)
        .unwrap_or(Dimensions {
            width: 2048,
            height: 1024,
        });
    if !(256..=8192).contains(&size.width) || size.height.checked_mul(2) != Some(size.width) {
        return Err("全景服务需要 2∶1 画幅，宽度 256 到 8192 像素".into());
    }
    Ok(size)
}

impl Session {
    pub fn picture_plan(
        &self,
        id: Id,
        cap: Capability,
        prompt: &str,
        service_id: Option<&str>,
    ) -> Result<Estimate> {
        self.picture_plan_with_model(id, cap, prompt, service_id, None)
    }

    pub fn picture_plan_with_model(
        &self,
        id: Id,
        cap: Capability,
        prompt: &str,
        service_id: Option<&str>,
        model_id: Option<&str>,
    ) -> Result<Estimate> {
        self.picture_plan_with_seed(id, cap, prompt, service_id, model_id, None)
    }

    /// Review the selected model with an optional explicit seed. This never
    /// uploads images, runs the graph or allocates a new generation task.
    pub fn picture_plan_with_seed(
        &self,
        id: Id,
        cap: Capability,
        prompt: &str,
        service_id: Option<&str>,
        model_id: Option<&str>,
        seed: Option<u32>,
    ) -> Result<Estimate> {
        let options = PictureOptions {
            service_id,
            model: model_id,
            seed,
            ..Default::default()
        };
        Ok(self.plan_picture(id, cap, prompt, options)?.estimate)
    }

    fn plan_picture(
        &self,
        id: Id,
        cap: Capability,
        prompt: &str,
        options: PictureOptions<'_>,
    ) -> Result<PicturePlan<'_>> {
        if !cap.mask() {
            return Err("请指定局部重绘或全景扩展".into());
        }
        let node = self.node(id)?;
        let path = node.image.as_ref().ok_or("此操作需要原图")?;
        if node.camera().is_some() {
            return Err("请使用普通图片作为原图".into());
        }
        let (profile, active) =
            resolve_media_model(&self.services, cap, options.service_id, options.model)?;
        let model = (!active.is_empty()).then(|| active.clone());
        let source = picture_bytes(&self.root, path)?;
        let (size, prompt) = match cap {
            Capability::Panorama => (
                projection_size(profile, model.clone())?,
                imagery::panorama_prompt(prompt),
            ),
            _ => (image_size(&source)?, prompt.to_owned()),
        };
        let prepared = CreationRequest {
            capability: cap,
            prompt,
            model: model.clone(),
            aspect_ratio: None,
            resolution: None,
            generate_audio: None,
            size: Some(size),
            seconds: None,
            seed: options.seed,
            negative_prompt: None,
            anchor_strength: None,
            motion_guidance: None,
            performance_mode: None,
            lip_sync_window: None,
        }
        .prepare(profile, 1, CreationMedia::default())?;
        let request = prepared.request;
        let estimate = quote_for(
            profile,
            &active,
            cap,
            request.aspect_ratio.as_deref(),
            request.resolution.as_deref(),
            None,
            None,
            1,
            true,
        )?;
        let charge = if estimate.is_some() {
            "会发送图片和蒙版。预估费用仅供参考，由外部服务实际计费，停止接收可能仍会计费"
        } else {
            "会发送图片和蒙版。由外部服务计费，拍嗒无法预估金额"
        };
        let digest = generation::sha256_hex(&source);
        // Bind the upload and provider to the resolved values, including the
        // selected workflow revision and the model's effective seed. Only the
        // digest is exposed. The actual mask/placement is a separate argument
        // of the confirmed edit, never inferred from a text instruction.
        let fields = serde_json::to_vec(&(
            "paida-picture-v1",
            id,
            profile,
            &request,
            &prepared.workflow,
            &digest,
            &estimate,
        ))
        .map_err(|_| "无法核对图片预检参数")?;
        let negative_prompt_active = prepared
            .workflow
            .as_ref()
            .is_some_and(|w| w.negative_prompt_active);
        let cfg_active = prepared.workflow.as_ref().is_some_and(|w| w.cfg_active);
        let wire_prompt = request.prompt.clone();
        let estimate = Estimate {
            node_id: id,
            capability: cap,
            service_id: profile.id.clone(),
            model,
            reference_ids: vec![id],
            first_frame_id: None,
            last_frame_id: None,
            video_reference_ids: vec![],
            audio_reference_ids: vec![],
            frames: None,
            fps: None,
            workflow: prepared.workflow,
            text_reference_ids: vec![],
            text_reference_chars: 0,
            input_fingerprint: generation::sha256_hex(&fields),
            size: request.size,
            seconds: None,
            aspect_ratio: request.aspect_ratio.clone(),
            resolution: request.resolution.clone(),
            generate_audio: None,
            continuity_pack_id: None,
            pack_asset_ids: vec![],
            anchor_strength: None,
            motion_guidance: None,
            performance_mode: None,
            lip_sync_window: None,
            negative_prompt_active,
            cfg_active,
            no_onscreen_text: false,
            shot_scale: None,
            warnings: vec![],
            wire_prompt,
            wire_negative_prompt: None,
            estimate,
            charge,
        };
        Ok(PicturePlan {
            profile,
            source,
            digest,
            estimate,
            request,
            extras: prepared.extras,
        })
    }

    pub(crate) fn approve_picture(
        &self,
        node: Id,
        cap: Capability,
        prompt: &str,
        options: PictureOptions<'_>,
        task: Id,
    ) -> Result<ApprovedPicture> {
        let PicturePlan {
            profile,
            source,
            digest,
            estimate,
            mut request,
            extras,
        } = self.plan_picture(node, cap, prompt, options)?;
        if estimate.workflow.is_some() && options.if_input_fingerprint.is_none() {
            return Err(
                "请先调用 generation_plan 预检，并在提交时传入 if_input_fingerprint".into(),
            );
        }
        if options
            .if_input_fingerprint
            .is_some_and(|expected| expected != estimate.input_fingerprint)
        {
            return Err("工作流、参数或原图已改变，请重新预检".into());
        }
        let fixed = estimate.workflow.as_ref().is_some_and(|wf| wf.seed_fixed);
        if request.seed.is_none() && !fixed && profile.driver != Driver::Openai {
            request.seed = Some((task % 2_147_483_647) as u32);
        }
        let workflow = estimate.workflow.map(|mut plan| {
            plan.seed = request.seed;
            WorkflowTrace {
                plan,
                requested: Some(ShotParameters {
                    seed: options.seed,
                    ..Default::default()
                }),
                source_fingerprints: [(node, digest)].into(),
                video_reference_ids: vec![],
                audio_reference_ids: vec![],
            }
        });
        let origin = Origin {
            service_id: estimate.service_id,
            model: estimate.model,
            capability: cap,
            references: vec![node],
            text_reference_ids: Vec::new(),
            workflow,
            seed: request.seed,
            continuity: None,
        };
        Ok(ApprovedPicture {
            source,
            origin,
            profile: profile.clone(),
            request,
            extras,
        })
    }
}

impl ApprovedPicture {
    pub(crate) fn width(&self) -> Result<u32> {
        self.request
            .size
            .map(|s| s.width)
            .ok_or_else(|| "全景配置缺少画幅".into())
    }

    pub(crate) fn run(
        self,
        source: &RgbaImage,
        mask: &GrayImage,
        stop: &AtomicBool,
        observer: &Observer<'_>,
    ) -> Result<RgbaImage> {
        let size = Dimensions {
            width: source.width(),
            height: source.height(),
        };
        if self.request.size != Some(size) || mask.dimensions() != source.dimensions() {
            return Err("实际图片或蒙版尺寸与预检不一致，未上传".into());
        }
        // Luminance and transparency masks cover the same selection.
        let rgba = RgbaImage::from_fn(mask.width(), mask.height(), |x, y| {
            let v = mask.get_pixel(x, y)[0];
            image::Rgba([v, v, v, 255 - v])
        });
        let mut input = self.request.into_input(vec![encode(source)?]);
        input.mask = Some(encode(&rgba)?);
        let bytes =
            generation::generate_with(&self.profile, input, Some(&self.extras), stop, observer)
                .map_err(|e| e.message)?;
        let output = decode(&bytes)?;
        if output.dimensions() == source.dimensions() {
            return Ok(output);
        }
        if u64::from(output.width()) * u64::from(source.height())
            != u64::from(source.width()) * u64::from(output.height())
        {
            return Err("返回画幅比例与输入不同，未覆盖原图".into());
        }
        Ok(image::imageops::resize(
            &output,
            source.width(),
            source.height(),
            image::imageops::FilterType::CatmullRom,
        ))
    }
}
