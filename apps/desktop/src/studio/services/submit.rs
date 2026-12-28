//! A single immutable selection serves direct generation and the optional parameter editor.
//! Planning is local. A send action validates the exact model, inputs and revision before dispatch.
mod direct;
pub(in crate::studio::services) use direct::DirectSubmissions;
mod picture;
mod probe;
mod shot;
use super::media_options::{DynamicLimitsCache, MediaConstraints, MediaTuple, QuoteKey};
use super::*;
use crate::canvas::Id;
use paida_core::render;
use paida_feature_connect::QuoteState;
use paida_generation::{Catalogue, Driver, ModelEntry, Profile};
use paida_service::{
    Operation,
    operations::{Generate, Task},
};
use shot::Binding;

#[derive(Clone, Debug)]
pub(super) struct CachedPlan {
    pub key: QuoteKey,
    pub quote: QuoteState,
    pub plan_size: Option<paida_generation::Dimensions>,
    pub plan_error: Option<String>,
    pub workflow: Option<paida_generation::WorkflowPlan>,
    approved: Option<render::Estimate>,
    provider_digest: Option<String>,
    seed: Option<u32>,
}

pub(in crate::studio) struct Review {
    pub(super) id: Id,
    pub(super) kind: Kind,
    pub(super) revision: u64,
    pub(super) operation: Option<Capability>,
    picture: Option<crate::studio::lab::FrozenPicture>,
    pub(in crate::studio) video_mode: render::VideoMode,
    pub(super) prompt: TextEdit,
    pub(super) binding: Binding,
    probe: probe::Probe,
    pub(super) available: Vec<Id>,
    pub(in crate::studio) uploads: Vec<Id>,
    pub(super) text_choices: Vec<Id>,
    pub(super) text_ids: Vec<Id>,
    pub(super) preview_open: bool,
    pub(super) first: usize,
    pub(super) selected: Option<String>,
    pub(super) model: Option<String>,
    pub(super) seconds: Option<u32>,
    pub(super) aspect_ratio: Option<String>,
    inherited_ratio: Option<&'static str>,
    pub(super) resolution: Option<String>,
    pub(super) generate_audio: Option<bool>,
    pub(super) count: u32,
    pub(in crate::studio) first_frame_id: Option<Id>,
    pub(in crate::studio) last_frame_id: Option<Id>,
    pub(in crate::studio) continuity_pack_id: Option<Id>,
    pub(super) pack_asset_count: usize,
    pub(super) anchor_strength: Option<paida_generation::AnchorStrength>,
    pub(super) motion_guidance: Option<paida_generation::MotionGuidance>,
    pub(in crate::studio) negative_prompt: TextEdit,
    pub(super) no_onscreen_text: Option<bool>,
    pub(super) shot_scale: Option<String>,
    pub(super) frozen_seed: u32,
    pub(super) error: String,
    pub(super) model_error: Option<String>,
    pub(super) limits_cache: DynamicLimitsCache,
    pub(super) plan_cache: Option<CachedPlan>,
    quote_evals: u64,
}

impl Review {
    pub(in crate::studio::services) fn negative_prompt_opt(&self) -> Option<String> {
        let trimmed = self.negative_prompt.text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    pub(in crate::studio::services) fn has_anchors(&self) -> bool {
        self.kind == Kind::Video
            && ((self.video_mode == render::VideoMode::FirstLastFrame && !self.uploads.is_empty())
                || self.first_frame_id.is_some())
    }

    pub(in crate::studio::services) fn cached_approved(
        &self,
        services: &Catalogue,
    ) -> Option<&render::Estimate> {
        self.cached_quote(services)
            .and_then(|c| c.approved.as_ref())
    }

    pub(in crate::studio) fn capability(&self, services: &Catalogue) -> Capability {
        if let Some(op) = self.operation {
            return op;
        }
        let mode = (self.kind == Kind::Video).then_some(self.video_mode);
        let cap = render::capability_for_request_with_anchors(
            services,
            self.selected.as_deref(),
            self.model.as_deref(),
            self.kind,
            self.uploads.len() + self.pack_asset_count,
            self.first_frame_id.is_some(),
            self.last_frame_id.is_some(),
            self.binding.videos.len(),
            self.binding.audios.len(),
            mode,
        )
        .unwrap_or_else(|_| {
            if self.video_mode == render::VideoMode::FirstLastFrame {
                Capability::FirstLastFrame
            } else {
                Capability::ReferenceToVideo
            }
        });
        if let Some(p) = services
            .profiles()
            .iter()
            .find(|p| self.selected.as_deref() == Some(p.id.as_str()))
            && let Some(m) = &self.model
            && shot_ui::typed(p, m)
        {
            let target = if cap == Capability::FirstLastFrame && self.uploads.is_empty() {
                Capability::ImageToVideo
            } else {
                cap
            };
            return shot_ui::editing_capability(p, m, mode, target);
        }
        cap
    }

    pub(super) fn set_video_mode(&mut self, mode: render::VideoMode, services: &Catalogue) {
        if self.kind != Kind::Video || self.operation.is_some() || self.video_mode == mode {
            return;
        }
        if self.typed(services) || self.has_alternate() {
            if self.mode_allowed(services, mode) {
                self.switch_typed(mode, services);
            }
            return;
        }
        let before = self.capability(services);
        self.video_mode = mode;
        if mode == render::VideoMode::FirstLastFrame && self.uploads.len() > 2 {
            self.uploads.truncate(2);
        }
        self.after_slot_change(services, before);
    }

    pub(super) fn swap_keyframes(&mut self) {
        if self.kind == Kind::Video
            && self.video_mode == render::VideoMode::FirstLastFrame
            && self.uploads.len() == 2
        {
            self.uploads.swap(0, 1);
            self.first = 0;
            self.invalidate_plan();
            self.error.clear();
        }
    }

    pub(super) fn tuple(&self) -> MediaTuple {
        MediaTuple {
            seconds: self.seconds,
            resolution: self.resolution.clone(),
            aspect_ratio: self.aspect_ratio.clone(),
            generate_audio: self.generate_audio,
        }
    }

    fn set_tuple(&mut self, tuple: MediaTuple) {
        self.seconds = tuple.seconds;
        self.resolution = tuple.resolution;
        self.aspect_ratio = tuple.aspect_ratio;
        self.generate_audio = tuple.generate_audio;
    }

    pub(super) fn invalidate_plan(&mut self) {
        self.plan_cache = None;
        self.probe.invalidate();
    }

    /// Resolves `(profile, model)` strictly without hidden model substitution.
    pub(super) fn resolve_active<'a>(
        &self,
        services: &'a Catalogue,
    ) -> Result<(&'a Profile, ModelEntry), Option<String>> {
        let cap = self.capability(services);
        let profile = services
            .resolve(cap, self.selected.as_deref())
            .map_err(|_| None)?;
        profile
            .select_model(cap, self.model.as_deref())
            .map(|m| (profile, m))
            .map_err(|err| Some(err))
    }

    /// Reconciles active model selection, dynamic JS parameter cache, and
    /// legal `(seconds, resolution, aspect_ratio, generate_audio)` tuple.
    pub(super) fn reconcile_with(&mut self, services: &Catalogue, pick_default_model: bool) {
        self.model_error = None;
        self.invalidate_plan();
        let cap = self.capability(services);
        let Ok(profile) = services.resolve(cap, self.selected.as_deref()).cloned() else {
            if self.selected.is_some() || self.model.is_some() {
                self.model_error = Some(format!(
                    "已选模型不支持{}，请调整素材或重新选模型",
                    cap.label()
                ));
            }
            return;
        };
        let masked = self.operation.is_some();
        if masked {
            // Even when the provider came from a default, keep the exact
            // connection visible and pinned for the lifetime of this review.
            self.selected = Some(profile.id.clone());
            self.set_tuple(MediaTuple::default());
        }
        let chosen = if pick_default_model {
            None
        } else {
            self.model.as_deref()
        };
        let model_entry = match profile.select_model(cap, chosen) {
            Ok(m) => m,
            Err(err) if chosen.is_none() => {
                let mut models = profile.models_for(cap).into_iter();
                let Some(first) = models.next() else {
                    self.model_error = Some(err);
                    return;
                };
                if masked && models.next().is_some() {
                    self.model = None;
                    self.model_error = Some(format!("有多个{}模型，请显式选择模型", cap.label()));
                    return;
                }
                first
            }
            Err(err) => {
                // A previously selected model was removed or disabled.
                // Only a new, explicit selection can replace it.
                self.model_error = Some(err);
                return;
            }
        };
        self.model = Some(model_entry.id.clone());
        if shot_ui::typed(&profile, &model_entry.id) {
            self.selected = Some(profile.id.clone());
            self.reconcile_spec(&profile, &model_entry.id, cap);
            return;
        }
        let dyn_limits = self.limits_cache.ensure(&profile, &model_entry.id, cap);
        let constraints = MediaConstraints::build(&profile, &model_entry, cap, Some(dyn_limits));
        if let Some(err) = constraints.dynamic_error.clone() {
            self.model_error = Some(err);
            self.set_tuple(MediaTuple::default());
            return;
        }
        let next = constraints.reconcile_tuple(self.tuple(), profile.seconds, false);
        self.set_tuple(next);
    }

    pub(super) fn on_services_changed(&mut self, services: &Catalogue) {
        self.limits_cache.clear();
        self.reconcile_with(services, self.model.is_none());
    }

    pub(super) fn toggle(&mut self, id: Id, services: &Catalogue) {
        if self.operation.is_some() {
            return;
        }
        let before = self.capability(services);
        if !self.available.contains(&id) {
            return;
        }
        if self.binding.tail == Some(id) {
            self.binding.tail = None;
        } else if let Some(index) = self.uploads.iter().position(|x| *x == id) {
            self.uploads.remove(index);
            if self.kind == Kind::Video
                && self.video_mode == render::VideoMode::FirstLastFrame
                && index == 0
            {
                self.binding.tail = self.uploads.pop();
            }
        } else {
            if self.kind == Kind::Video
                && self.video_mode == render::VideoMode::FirstLastFrame
                && self.uploads.len() >= 2
            {
                self.error = "首尾帧模式最多选择首帧和尾帧共 2 张图片，请先取消已选帧".into();
                return;
            }
            self.uploads.push(id);
            if let Some(tail) = self.binding.tail.take() {
                self.uploads.push(tail);
            }
        }
        self.after_slot_change(services, before);
    }

    pub(super) fn select_provider(&mut self, id: String, services: &Catalogue) {
        if self.selected.as_ref() == Some(&id) && self.typed(services) {
            return;
        }
        self.binding.seed = None;
        self.selected = Some(id);
        self.model = None;
        self.set_tuple(MediaTuple::default());
        self.limits_cache.clear();
        self.error.clear();
        self.reconcile_with(services, true);
    }

    pub(super) fn select_model(&mut self, model_id: String, services: &Catalogue) {
        if self.operation.is_none()
            && self.model.as_ref() == Some(&model_id)
            && self.typed(services)
        {
            return;
        }
        self.binding.seed = None;
        self.model = Some(model_id);
        self.set_tuple(MediaTuple::default());
        self.error.clear();
        self.reconcile_with(services, false);
    }

    pub(super) fn set_duration(&mut self, secs: u32, services: &Catalogue) {
        if let Ok((profile, model)) = self.resolve_active(services) {
            let cap = self.capability(services);
            let dyn_limits = self.limits_cache.ensure(profile, &model.id, cap);
            let constraints = MediaConstraints::build(profile, &model, cap, Some(dyn_limits));
            self.set_tuple(constraints.apply_duration(self.tuple(), secs, false));
            self.invalidate_plan();
            self.error.clear();
        }
    }

    pub(super) fn set_resolution(&mut self, res: Option<String>, services: &Catalogue) {
        if let Ok((profile, model)) = self.resolve_active(services) {
            let cap = self.capability(services);
            let dyn_limits = self.limits_cache.ensure(profile, &model.id, cap);
            let constraints = MediaConstraints::build(profile, &model, cap, Some(dyn_limits));
            self.set_tuple(constraints.apply_resolution(self.tuple(), res, false));
            self.invalidate_plan();
            self.error.clear();
        }
    }

    pub(super) fn set_ratio(&mut self, ratio: Option<String>, services: &Catalogue) {
        if let Ok((profile, model)) = self.resolve_active(services) {
            let cap = self.capability(services);
            let dyn_limits = self.limits_cache.ensure(profile, &model.id, cap);
            let constraints = MediaConstraints::build(profile, &model, cap, Some(dyn_limits));
            self.set_tuple(constraints.apply_ratio(self.tuple(), ratio, false));
            self.invalidate_plan();
            self.error.clear();
        }
    }

    pub(super) fn toggle_audio(&mut self, services: &Catalogue) {
        if let Ok((profile, model)) = self.resolve_active(services) {
            let cap = self.capability(services);
            let dyn_limits = self.limits_cache.ensure(profile, &model.id, cap);
            let constraints = MediaConstraints::build(profile, &model, cap, Some(dyn_limits));
            if constraints.supports_audio_toggle {
                let cur = self.generate_audio.unwrap_or(false);
                self.generate_audio = Some(!cur);
                self.invalidate_plan();
                self.error.clear();
            }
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
        );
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
            let options = render::Options {
                service_id: Some(profile.id.clone()),
                model: model_opt.clone(),
                references: Some(self.uploads.clone()),
                first_frame_id: self.first_frame_id,
                last_frame_id: self.last_frame_id,
                text_reference_ids: self.text_ids.clone(),
                video_reference_ids: self.binding.videos.clone(),
                audio_reference_ids: self.binding.audios.clone(),
                video_mode: (self.kind == Kind::Video).then_some(self.video_mode),
                size: None,
                seconds: if cap.video() { self.seconds } else { None },
                seed,
                aspect_ratio: self.aspect_ratio.clone(),
                resolution: self.resolution.clone(),
                generate_audio: self.generate_audio,
                continuity_pack_id: self.continuity_pack_id,
                anchor_strength: self.has_anchors().then_some(self.anchor_strength).flatten(),
                motion_guidance: (!self.binding.videos.is_empty())
                    .then_some(self.motion_guidance)
                    .flatten(),
                negative_prompt: self.negative_prompt_opt(),
                no_onscreen_text: self.no_onscreen_text,
                shot_scale: self.shot_scale.clone(),
            };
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
        Some(QuoteKey::new(
            profile,
            &model.id,
            cap,
            &self.tuple(),
            self.uploads.len(),
            self.operation.is_some(),
        ))
    }

    pub(super) fn cached_quote(&self, services: &Catalogue) -> Option<&CachedPlan> {
        let key = self.current_quote_key(services)?;
        self.plan_cache.as_ref().filter(|c| c.key == key)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(super) fn quote_evals(&self) -> u64 {
        self.quote_evals
    }
}

pub(super) fn explicit_model_id(profile: &Profile, model_id: &str) -> Option<String> {
    if !profile.models.is_empty() {
        let trimmed = model_id.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    } else {
        let trimmed = profile.model.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }
}

pub(super) fn eligible_models(profile: &Profile, cap: Capability) -> Vec<ModelEntry> {
    profile.models_for(cap)
}

impl Studio {
    pub(in crate::studio) fn refresh_review_plan(&mut self) {
        if let Some(mut review) = self.gen_ui.review.take() {
            review.refresh_plan(&self.session);
            self.gen_ui.review = Some(review);
        }
    }

    fn prepare_canvas(&mut self, id: Id) -> Option<Review> {
        if let Some(note) = crate::studio::panel::composer::keyframes::invalid_frame(self, id) {
            self.session.jobs.note(note);
            return None;
        }
        self.pin_node_model(id);
        self.sync_text();
        let node = self.session.board.get(id)?;
        if node.kind == Kind::Video {
            if self.session.jobs.generating_all(id).len() >= 4 {
                self.session
                    .jobs
                    .note("此视频节点已有 4 个并发生成任务，请稍后再试");
                return None;
            }
        } else if self.session.jobs.generating(id).is_some() {
            self.session.jobs.note("当前节点正在生成");
            return None;
        }
        if matches!(node.kind, Kind::Text | Kind::Stage3D | Kind::Timeline)
            || node.camera().is_some()
        {
            return None;
        }
        if let Some(note) = self.director_reuse_issue(id) {
            self.session.jobs.note(note);
            return None;
        }
        let mut text_choices = self.session.ordered_text_inputs(id);
        self.draft.order_director_sources(id, &mut text_choices);
        let (available, uploads) = crate::studio::panel::composer::image_inputs(self, node);
        let (prompt, inherited_ratio) = self.drama_shot_prompt(node);
        let kind = node.kind;
        let prefs = self.draft.prefs_for(id).cloned();
        let video_mode = if kind == Kind::Video {
            prefs.as_ref().map(|p| p.video_mode).unwrap_or_default()
        } else {
            render::VideoMode::Reference
        };
        let frozen_seed = (paida_core::project::uid() % 2_000_000_000) as u32 + 1;
        let has_explicit_model = prefs.as_ref().and_then(|p| p.model_id.as_ref()).is_some();
        let (first_frame_id, last_frame_id) =
            if kind == Kind::Video && video_mode == render::VideoMode::Reference {
                crate::studio::panel::composer::anchors::resolve_reference_anchors(self, id)
            } else {
                (None, None)
            };
        let continuity_pack_id = prefs.as_ref().and_then(|p| p.continuity_pack_id);
        let pack_asset_count = if kind == Kind::Video
            && video_mode == render::VideoMode::FirstLastFrame
        {
            0
        } else {
            continuity_pack_id
                .and_then(|pid| self.board.continuity_packs.get(&pid))
                .map_or(0, |p| p.ordered_assets().len())
        };
        let mut review = Review {
            id,
            kind,
            revision: self.session.revision,
            operation: None,
            picture: None,
            video_mode,
            prompt: crate::studio::panel::media_editor(&prompt),
            binding: Binding::new(self, id, prefs.as_ref(), video_mode),
            available,
            uploads,
            text_ids: text_choices.clone(),
            text_choices,
            preview_open: false,
            first: 0,
            selected: prefs.as_ref().and_then(|p| p.service_id.clone()),
            model: prefs.as_ref().and_then(|p| p.model_id.clone()),
            seconds: prefs.as_ref().and_then(|p| p.seconds),
            inherited_ratio,
            aspect_ratio: prefs
                .as_ref()
                .and_then(|p| p.aspect_ratio.clone())
                .or_else(|| inherited_ratio.map(str::to_owned)),
            resolution: prefs.as_ref().and_then(|p| p.resolution.clone()),
            generate_audio: prefs.as_ref().and_then(|p| p.generate_audio),
            count: prefs.as_ref().map(|p| p.count.clamp(1, 4)).unwrap_or(1),
            first_frame_id,
            last_frame_id,
            continuity_pack_id,
            pack_asset_count,
            anchor_strength: prefs.as_ref().and_then(|p| p.anchor_strength),
            motion_guidance: prefs.as_ref().and_then(|p| p.motion_guidance),
            negative_prompt: TextEdit::new(
                prefs
                    .as_ref()
                    .and_then(|p| p.negative_prompt.as_deref())
                    .unwrap_or(""),
            ),
            no_onscreen_text: prefs.as_ref().and_then(|p| p.no_onscreen_text),
            shot_scale: prefs.as_ref().and_then(|p| p.shot_scale.clone()),
            frozen_seed,
            error: String::new(),
            model_error: None,
            limits_cache: DynamicLimitsCache::default(),
            plan_cache: None,
            probe: Default::default(),
            quote_evals: 0,
        };
        review.reconcile_with(&self.session.services, !has_explicit_model);
        review.refresh_plan(&self.session);
        self.draft.close_popover();
        self.deck.stop();
        self.reconcile();
        Some(review)
    }

    pub(in crate::studio) fn review_picture(&mut self, id: Id, op: Capability, prompt: String) {
        self.sync_text();
        let frozen_seed = (paida_core::project::uid() % 2_000_000_000) as u32 + 1;
        let (selected, model) = self.picture_model(id, op);
        let pick_default = model.is_none();
        let mut review = Review {
            id,
            kind: Kind::Image,
            revision: self.session.revision,
            operation: Some(op),
            picture: self.freeze_picture(),
            video_mode: render::VideoMode::Reference,
            prompt: TextEdit::new(&prompt),
            binding: Binding::default(),
            available: vec![id],
            uploads: vec![id],
            text_choices: vec![],
            text_ids: vec![],
            preview_open: false,
            first: 0,
            selected,
            model,
            seconds: None,
            aspect_ratio: None,
            inherited_ratio: None,
            resolution: None,
            generate_audio: None,
            count: 1,
            first_frame_id: None,
            last_frame_id: None,
            continuity_pack_id: None,
            pack_asset_count: 0,
            anchor_strength: None,
            motion_guidance: None,
            negative_prompt: TextEdit::new(""),
            no_onscreen_text: None,
            shot_scale: None,
            frozen_seed,
            error: String::new(),
            model_error: None,
            limits_cache: DynamicLimitsCache::default(),
            plan_cache: None,
            probe: Default::default(),
            quote_evals: 0,
        };
        review.reconcile_with(&self.session.services, pick_default);
        review.refresh_plan(&self.session);
        self.gen_ui.review = Some(review);
    }

    pub(super) fn submit_review(&mut self) -> Result<(), String> {
        let Some(mut review) = self.gen_ui.review.take() else {
            return Err("请重新选择节点".into());
        };
        match self.send_prepared(&mut review) {
            Ok(()) => Ok(()),
            Err(err) => {
                if review.operation.is_some() {
                    review.invalidate_plan();
                }
                review.error = err.clone();
                self.gen_ui.review = Some(review);
                Err(err)
            }
        }
    }

    fn send_prepared(&mut self, review: &mut Review) -> Result<(), String> {
        if let Some(message) = &review.model_error {
            return Err(message.clone());
        }
        if let Some(message) = review
            .cached_quote(&self.session.services)
            .and_then(|plan| plan.plan_error.clone())
        {
            return Err(message);
        }
        let cap = review.capability(&self.session.services);
        if review.revision != self.session.revision {
            return Err("画布已变化，请重新生成".into());
        }
        if review.waiting() {
            return Err("本机正在检查参考素材，请稍候".into());
        }
        if review.preview_open || review.binding.editor {
            return Err("请先返回生成参数".into());
        }
        let provider = self
            .session
            .services
            .resolve(cap, review.selected.as_deref())?
            .clone();
        if let Some(op) = review.operation {
            let approval = review.approve_picture(&self.session, &provider, op)?;
            return self.submit_picture_via(false, Some(approval));
        }
        if let Some(error) = review.prompt_error(self) {
            return Err(error);
        }
        let typed = review.typed(&self.session.services);
        let is_video = review.kind == Kind::Video;
        let count = if is_video {
            review.count.clamp(1, 4)
        } else {
            1
        };
        let pending = self.session.jobs.generating_all(review.id).len() as u32;
        if is_video && pending + count > 4 {
            return Err(format!(
                "此视频节点已有 {pending} 个任务在执行，最多还可再提交 {} 份",
                4u32.saturating_sub(pending)
            ));
        }
        let model_entry = provider.select_model(cap, review.model.as_deref())?;
        let dyn_limits = review.limits_cache.ensure(&provider, &model_entry.id, cap);
        let constraints = MediaConstraints::build(&provider, &model_entry, cap, Some(dyn_limits));
        if let Some(err) = constraints.dynamic_error.clone() {
            return Err(err);
        }
        let tuple = review.tuple();
        if !typed && !constraints.is_valid_tuple(&tuple) {
            return Err("所选参数组合不受当前模型支持，请重新选择".into());
        }
        let model_override = explicit_model_id(&provider, &model_entry.id);
        let seconds = if typed {
            tuple.seconds
        } else if cap.video() {
            tuple.seconds.or(provider.seconds)
        } else {
            None
        };
        let aspect_ratio = tuple.aspect_ratio;
        let resolution = tuple.resolution;
        let generate_audio = if typed || constraints.supports_audio_toggle {
            tuple.generate_audio
        } else {
            None
        };
        let node_id = review.id;
        let prompt = review.prompt.text.clone();
        let service_id = provider.id.clone();
        let uploads = review.uploads.clone();
        let revision = review.revision;
        let base_seed = review.frozen_seed;
        // Validate exact tuple through the shared planner before submitting any batch item.
        let first_seed = if typed {
            review.request_seed(&self.session.services)
        } else {
            (count > 1 || provider.driver != Driver::Openai).then_some(base_seed % 2_147_483_647)
        };
        let neg_opt = review.negative_prompt_opt();
        let active_anchor_strength = review
            .has_anchors()
            .then_some(review.anchor_strength)
            .flatten();
        let active_motion_guidance = (!review.binding.videos.is_empty())
            .then_some(review.motion_guidance)
            .flatten();
        let estimated = self.session.generation_plan(
            node_id,
            review.kind,
            &prompt,
            render::Options {
                service_id: Some(service_id.clone()),
                model: model_override.clone(),
                references: Some(uploads.clone()),
                first_frame_id: review.first_frame_id,
                last_frame_id: review.last_frame_id,
                text_reference_ids: review.text_ids.clone(),
                video_reference_ids: review.binding.videos.clone(),
                audio_reference_ids: review.binding.audios.clone(),
                video_mode: is_video.then_some(review.video_mode),
                size: None,
                seconds,
                seed: first_seed,
                aspect_ratio: aspect_ratio.clone(),
                resolution: resolution.clone(),
                generate_audio,
                continuity_pack_id: review.continuity_pack_id,
                anchor_strength: active_anchor_strength,
                motion_guidance: active_motion_guidance,
                negative_prompt: neg_opt.clone(),
                no_onscreen_text: review.no_onscreen_text,
                shot_scale: review.shot_scale.clone(),
            },
        )?;
        if typed {
            let digest = shot_ui::profile_digest(&provider)?;
            let unchanged = review
                .cached_quote(&self.session.services)
                .is_some_and(|p| {
                    p.approved.as_ref() == Some(&estimated)
                        && p.workflow.is_some()
                        && p.seed == first_seed
                        && p.provider_digest.as_ref() == Some(&digest)
                });
            if !unchanged || count != 1 {
                review.invalidate_plan();
                return Err("模型、服务或输入已变更，请重新生成".into());
            }
        }
        let mut sent = 0u32;
        for i in 0..count {
            let request = Generate {
                node_id,
                if_input_fingerprint: typed.then(|| estimated.input_fingerprint.clone()),
                prompt: prompt.clone(),
                service_id: Some(service_id.clone()),
                model: model_override.clone(),
                reference_ids: Some(uploads.clone()),
                first_frame_id: review.first_frame_id,
                last_frame_id: review.last_frame_id,
                text_reference_ids: review.text_ids.clone(),
                video_reference_ids: review.binding.videos.clone(),
                audio_reference_ids: review.binding.audios.clone(),
                video_mode: is_video.then_some(review.video_mode),
                size: None,
                seconds,
                aspect_ratio: aspect_ratio.clone(),
                resolution: resolution.clone(),
                generate_audio,
                continuity_pack_id: review.continuity_pack_id,
                anchor_strength: active_anchor_strength,
                motion_guidance: active_motion_guidance,
                negative_prompt: neg_opt.clone(),
                no_onscreen_text: review.no_onscreen_text,
                shot_scale: review.shot_scale.clone(),
                seed: if typed {
                    first_seed
                } else {
                    (count > 1 || provider.driver != Driver::Openai)
                        .then(|| base_seed.wrapping_add(i) % 2_147_483_647)
                },
                confirm: true,
            };
            let operation = if !is_video {
                Operation::ImageGenerate(request)
            } else {
                Operation::Generate(request)
            };
            match self.enqueue(operation, Some(revision)) {
                Ok(task) => {
                    sent += 1;
                    if !is_video {
                        self.gen_ui.last_result = Some(task);
                    }
                }
                Err(err) => {
                    if sent > 0 {
                        self.session
                            .jobs
                            .note(format!("已提交 {sent} 份，其余未发送 · {err}"));
                        return Ok(());
                    }
                    return Err(err);
                }
            }
        }
        if count > 1 {
            self.session
                .jobs
                .note(format!("已提交 {sent} 份独立视频生成请求，结果乱序返回"));
        }
        if typed {
            let prefs = self.draft.prefs_mut(node_id);
            review.remember_shot(prefs);
            if review.inherited_ratio.is_some()
                && prefs.aspect_ratio.as_deref() == review.inherited_ratio
            {
                prefs.aspect_ratio = None;
            }
        }
        if is_video {
            let prefs = self.draft.prefs_mut(node_id);
            prefs.video_mode = review.video_mode;
            if review.video_mode == render::VideoMode::FirstLastFrame {
                prefs.keyframes = Some((uploads.first().copied(), uploads.get(1).copied()));
            }
        }
        Ok(())
    }
}
