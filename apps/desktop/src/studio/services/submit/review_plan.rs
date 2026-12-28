//! Local metadata-only preflight planning and quote caching for `Review`.
//! Extracted from `services/submit.rs` to keep both files well under the line cap.
use super::*;
use paida_core::render;
use paida_feature_connect::QuoteState;
use paida_generation::{Catalogue, Driver, ModelEntry, Profile};

#[derive(Clone, Debug)]
pub(in crate::studio::services) struct CachedPlan {
    pub key: QuoteKey,
    pub quote: QuoteState,
    pub plan_size: Option<paida_generation::Dimensions>,
    pub plan_error: Option<String>,
    pub workflow: Option<paida_generation::WorkflowPlan>,
    pub(super) approved: Option<render::Estimate>,
    pub(super) provider_digest: Option<String>,
    pub(super) seed: Option<u32>,
}

impl Review {
    pub(in crate::studio::services) fn cached_approved(
        &self,
        services: &Catalogue,
    ) -> Option<&render::Estimate> {
        self.cached_quote(services)
            .and_then(|c| c.approved.as_ref())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_render_options(
        &self,
        service_id: String,
        model: Option<String>,
        seconds: Option<u32>,
        seed: Option<u32>,
        aspect_ratio: Option<String>,
        resolution: Option<String>,
        generate_audio: Option<bool>,
    ) -> render::Options {
        let is_video = self.kind == Kind::Video;
        let active_perf = is_video
            .then_some(self.performance_mode)
            .flatten()
            .filter(|m| !m.is_default());
        let active_win = (active_perf == Some(paida_generation::PerformanceMode::LipSync))
            .then_some(self.lip_sync_window)
            .flatten();
        render::Options {
            service_id: Some(service_id),
            model,
            references: Some(self.uploads.clone()),
            first_frame_id: self.first_frame_id,
            last_frame_id: self.last_frame_id,
            text_reference_ids: self.text_ids.clone(),
            video_reference_ids: self.binding.videos.clone(),
            audio_reference_ids: self.binding.audios.clone(),
            video_mode: is_video.then_some(self.video_mode),
            size: None,
            seconds,
            seed,
            aspect_ratio,
            resolution,
            generate_audio,
            continuity_pack_id: self.continuity_pack_id,
            anchor_strength: self.has_anchors().then_some(self.anchor_strength).flatten(),
            motion_guidance: (!self.binding.videos.is_empty())
                .then_some(self.motion_guidance)
                .flatten(),
            negative_prompt: self.negative_prompt_opt(),
            no_onscreen_text: self.no_onscreen_text,
            shot_scale: self.shot_scale.clone(),
            performance_mode: active_perf,
            lip_sync_window: active_win,
        }
    }

    /// Computes and caches metadata-only quote/preflight via `Session::generation_plan`
    /// or `Session::picture_plan_with_seed`. Never runs during draw.
    pub(super) fn refresh_plan(&mut self, session: &paida_core::Session) {
        self.pack_asset_count = if self.kind == Kind::Video
            && self.video_mode == render::VideoMode::FirstLastFrame
        {
            0
        } else {
            self.continuity_pack_id
                .and_then(|pid| session.board.continuity_packs.get(&pid))
                .map_or(0, |p| p.ordered_assets().len())
        };
        let cap = self.capability(&session.services);
        let Ok((profile, model)) = self.resolve_active(&session.services) else {
            self.invalidate_plan();
            return;
        };
        let profile = profile.clone();
        let model_id = model.id.clone();
        let tuple = self.tuple();
        let prompt_non_empty = !self.prompt.text.trim().is_empty() || !self.text_ids.is_empty();
        let key = QuoteKey::new(
            &profile,
            &model_id,
            cap,
            &tuple,
            self.uploads.len(),
            self.operation.is_some(),
        )
        .with_dialogue(self.performance_mode, self.lip_sync_window);
        if self.operation.is_none() && self.plan_cache.as_ref().is_some_and(|c| c.key == key) {
            return;
        }
        let is_plugin = profile.driver == Driver::Plugin;
        let model_opt = explicit_model_id(&profile, &model_id);
        let mut seed = self.request_seed(&session.services);
        let plan_res = if let Some(op) = self.operation {
            self.plan_picture(session, &profile, &model_id, op)
                .map(|(estimate, effective_seed)| {
                    seed = effective_seed;
                    estimate
                })
        } else if prompt_non_empty && session.storage.project.is_some() {
            let options = self.build_render_options(
                profile.id.clone(),
                model_opt.clone(),
                if cap.video() { self.seconds } else { None },
                seed,
                self.aspect_ratio.clone(),
                self.resolution.clone(),
                self.generate_audio,
            );
            if shot_ui::typed(&profile, &model_id)
                && (!options.video_reference_ids.is_empty()
                    || !options.audio_reference_ids.is_empty())
            {
                self.submit_probe(session, &profile, key, options);
                return;
            }
            session.generation_plan(self.id, self.kind, &self.prompt.text, options)
        } else {
            Err(String::new())
        };

        if is_plugin {
            self.quote_evals = self.quote_evals.saturating_add(1);
        }

        let cached = match plan_res {
            Ok(est) => {
                let quote = if is_plugin {
                    QuoteState::from_estimate(
                        est.estimate.clone().map(|q| (q.amount, q.unit, q.detail)),
                    )
                } else {
                    QuoteState::NotApplicable
                };
                CachedPlan {
                    key,
                    quote,
                    plan_size: est.size,
                    workflow: est.workflow.clone(),
                    seed,
                    provider_digest: if est.workflow.is_some() || self.operation.is_some() {
                        shot_ui::profile_digest(&profile).ok()
                    } else {
                        None
                    },
                    approved: Some(est),
                    plan_error: None,
                }
            }
            Err(err) => {
                let quote = if is_plugin {
                    discovery::evaluate_quote(
                        &profile,
                        &model_id,
                        cap,
                        self.aspect_ratio.as_deref(),
                        self.resolution.as_deref(),
                        if cap.video() {
                            self.seconds.or(profile.seconds)
                        } else {
                            None
                        },
                        self.generate_audio,
                        self.uploads.len(),
                    )
                } else {
                    QuoteState::NotApplicable
                };
                CachedPlan {
                    key,
                    quote,
                    plan_size: profile.size,
                    workflow: None,
                    approved: None,
                    provider_digest: None,
                    seed: None,
                    plan_error: (!err.is_empty()).then_some(err),
                }
            }
        };
        self.plan_cache = Some(cached);
    }

    pub(super) fn current_quote_key(&self, services: &Catalogue) -> Option<QuoteKey> {
        let cap = self.capability(services);
        let (profile, model) = self.resolve_active(services).ok()?;
        Some(
            QuoteKey::new(
                profile,
                &model.id,
                cap,
                &self.tuple(),
                self.uploads.len(),
                self.operation.is_some(),
            )
            .with_dialogue(self.performance_mode, self.lip_sync_window),
        )
    }

    pub(in crate::studio::services) fn cached_quote(
        &self,
        services: &Catalogue,
    ) -> Option<&CachedPlan> {
        let key = self.current_quote_key(services)?;
        self.plan_cache.as_ref().filter(|c| c.key == key)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(in crate::studio::services) fn quote_evals(&self) -> u64 {
        self.quote_evals
    }
}

pub(in crate::studio::services) fn explicit_model_id(
    profile: &Profile,
    model_id: &str,
) -> Option<String> {
    if !profile.models.is_empty() {
        let trimmed = model_id.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    } else {
        let trimmed = profile.model.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }
}

pub(in crate::studio::services) fn eligible_models(
    profile: &Profile,
    cap: Capability,
) -> Vec<ModelEntry> {
    profile.models_for(cap)
}
