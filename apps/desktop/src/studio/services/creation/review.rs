//! Local preparation is part of a single Generate action. The worker receives
//! that exact request, including the resolved seed and ordered references.
use super::*;
use crate::canvas::Kind;
use paida_core::render::{CreationRequest, capability_for_request};

impl Studio {
    pub(super) fn creation_wire_prompt(&self) -> Result<String, String> {
        let typed = resolve_selection(self).is_some_and(|(p, m)| shot_ui::typed(p, &m.id));
        self.gen_ui.creation.snapshot().outbound_prompt(typed)
    }

    pub(super) fn submit_creation(&mut self, expected: CreateMode, tx: &mut rune::Tx) {
        let cs = &self.gen_ui.creation;
        if cs.mode != expected
            || self.gen_ui.page() != Some(expected)
            || self.gen_ui.visible()
            || self.project_transition_pending()
            || cs.active_job.is_some()
            || cs.wire_open
            || cs.prompt.is_composing()
        {
            return;
        }
        let cs = &mut self.gen_ui.creation;
        cs.stop_preview();
        cs.popover = None;
        cs.error = None;
        cs.error_kind = None;
        match self.prepare_creation() {
            Ok(plan) => runner::start(self, plan, tx),
            Err(error) => {
                self.gen_ui.creation.error = Some(error);
                self.gen_ui.creation.error_kind = Some(ErrorKind::Rejected);
            }
        }
        tx.instant();
    }

    pub(in crate::studio::services) fn prepare_creation(&mut self) -> Result<CreationPlan, String> {
        let cs = &self.gen_ui.creation;
        if cs.loading_reference.is_some() {
            return Err("正在处理本机参考素材，请完成后再生成".into());
        }
        if let Some(note) = cs.recovery_hint() {
            return Err(note);
        }
        if cs.prompt.text.trim().is_empty() {
            return Err("请先输入创作提示词".into());
        }
        if cs.keyframes() && cs.refs.is_empty() {
            return Err("请先指定首帧图片，尾帧不能替代首帧".into());
        }
        if cs.params.count != 1 {
            return Err("每次只发送一条请求，请将数量改为 1".into());
        }
        let (profile, model) = resolve_selection(self)
            .map(|(p, m)| (p.clone(), m))
            .ok_or_else(|| "所选模型尚未配置或已停用，请重新选择模型或前往设置".to_owned())?;
        let typed = shot_ui::typed(&profile, &model.id);
        let image_count = cs.reference_count(RefKind::Image);
        let total_images = image_count + usize::from(cs.last_frame.is_some());
        let video = cs.mode == CreateMode::Video;
        if typed {
            let branch = cs.branch(&profile, &model.id);
            if branch == Capability::ReferenceToVideo && cs.refs.is_empty() {
                return Err("全能参考至少需要一份素材，请选择图片、视频或音频".into());
            }
            if branch == Capability::FirstLastFrame && cs.last_frame.is_none() {
                return Err("此模型需要首尾两帧，请再指定尾帧".into());
            }
            if branch == Capability::Edit && image_count == 0 {
                return Err("此模型需要参考图片，请先添加素材".into());
            }
        }
        let cap = capability_for_request(
            &self.session.services,
            Some(&profile.id),
            Some(&model.id),
            if video { Kind::Video } else { Kind::Image },
            total_images,
            cs.reference_count(RefKind::Video),
            cs.reference_count(RefKind::Audio),
            video.then_some(cs.video_mode),
        )?;
        if !model.capabilities.contains(&cap) {
            return Err(format!(
                "{} 不支持当前模式，请调整素材或选择兼容模型",
                model.display_name()
            ));
        }
        let cs = &mut self.gen_ui.creation;
        if typed {
            if cs.branch(&profile, &model.id) != cap {
                return Err("请按当前模式补齐首尾帧或参考素材".into());
            }
            cs.reconcile_spec(&profile, &model.id);
        } else {
            if cs.model_managed {
                return Err("原模型已不可用，请重新配置或选择模型".into());
            }
            if !video {
                cs.sync_custom_dims();
            }
            let dynamic = cs.dynamic_cache.ensure(&profile, &model.id, cap);
            let limits = MediaConstraints::build(&profile, &model, cap, Some(dynamic));
            if let Some(error) = limits.dynamic_error.clone() {
                return Err(error);
            }
            let tuple = cs.tuple();
            if !limits.is_valid_tuple(&tuple) {
                return Err("所选参数组合不受当前模型支持，请调整后重试".into());
            }
            let max =
                limits.max_inputs_for(tuple.aspect_ratio.as_deref(), tuple.resolution.as_deref());
            if total_images > max {
                return Err(format!(
                    "当前模型或规格最多支持 {max} 张参考图，已选择 {total_images} 张"
                ));
            }
            if !limits.supports_audio_toggle {
                cs.params.generate_audio = None;
            }
        }
        cs.params.capability = cap;
        let shot = cs.snapshot();
        let prompt = shot.outbound_prompt(typed)?;
        let params = cs.params.clone();
        // Some providers reserve zero as a random-seed sentinel. Keep a
        // generated seed replayable without changing an explicit user value.
        let frozen = (paida_core::project::uid() % 2_147_483_646) as u32 + 1;
        let requested_seed = if typed {
            cs.spec(&profile, &model.id)
                .and_then(|spec| shot_ui::local_seed(&cs.values(), &spec, frozen))
        } else {
            shot.seed
                .or_else(|| (profile.driver != Driver::Openai).then_some(frozen))
        };
        let request = creation_request(&profile, &model.id, &params, &prompt, requested_seed);
        let prepared = request.prepare(&profile, image_count, shot.media())?;
        self.refresh_creation_quote();
        Ok(CreationPlan {
            profile_digest: shot_ui::profile_digest(&profile)?,
            mode: self.gen_ui.creation.mode,
            service_id: profile.id,
            model_id: model.id,
            params,
            prepared,
            shot,
        })
    }
}

fn creation_request(
    profile: &Profile,
    model: &str,
    params: &GenParams,
    prompt: &str,
    seed: Option<u32>,
) -> CreationRequest {
    CreationRequest {
        capability: params.capability,
        model: super::super::submit::explicit_model_id(profile, model),
        prompt: prompt.to_owned(),
        aspect_ratio: params.aspect_ratio.clone(),
        resolution: params.resolution.clone(),
        generate_audio: params.generate_audio,
        size: params.dimensions,
        seconds: params.seconds,
        seed,
        negative_prompt: None,
        anchor_strength: None,
        motion_guidance: None,
        performance_mode: None,
        lip_sync_window: None,
    }
}

impl CreationPlan {
    pub(super) fn unchanged(&self, cs: &CreationState) -> bool {
        self.mode == cs.mode
            && (!self.shot.model_managed
                || (cs.selected_model_id.is_some() && cs.selected_service_id.is_some()))
            && self.params == cs.params
            && self.shot == cs.snapshot()
            && cs
                .selected_model_id
                .as_ref()
                .is_none_or(|model| *model == self.model_id)
            && cs
                .selected_service_id
                .as_ref()
                .is_none_or(|service| *service == self.service_id)
    }

    pub(super) fn validate_profile(&self, profile: &Profile) -> Result<(), String> {
        if self.profile_digest != shot_ui::profile_digest(profile)? {
            return Err("服务配置已变更，请重新生成".into());
        }
        Ok(())
    }
}
