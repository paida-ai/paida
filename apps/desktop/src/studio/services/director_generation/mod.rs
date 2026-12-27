//! Only the generate button submits a proposal. Parameter edits and estimates are local.
use super::{
    Catalogue, MediaConstraints, MediaTuple, Studio, TextEdit, Tx,
    media_options::DynamicLimitsCache, shot_ui,
};
use paida_core::{
    canvas::{Id, Kind},
    director::{GenerationChoice, GenerationPreview, GenerationReview},
    render::{self, VideoMode},
};
use paida_feature_timeline_extras::ProposalKey;
use rune::{Key, KeyEvent};
use std::time::{Duration, Instant};

mod parameters;
mod view;
use parameters::Parameter;
pub(in crate::studio) use view::generation_view;
#[cfg(test)]
mod tests;

pub(in crate::studio) fn generation_destination(p: &GenerationPreview) -> String {
    let title = p.target_title.as_deref().unwrap_or(&p.title);
    match (p.kind.as_str(), p.target_node_id) {
        ("video", Some(_)) => format!("为「{title}」添加视频候选，保留已选版本"),
        ("video", None) => format!("新建视频节点「{title}」"),
        (_, Some(_)) => format!("回填空图片节点「{title}」"),
        (_, None) => format!("新建图片节点「{title}」"),
    }
}

pub(in crate::studio) fn generation_sources(p: &GenerationPreview) -> Vec<String> {
    let ordered = p
        .reference_ids
        .iter()
        .chain(&p.video_reference_ids)
        .chain(&p.audio_reference_ids)
        .chain(&p.text_reference_ids);
    ordered
        .enumerate()
        .map(|(i, id)| {
            let start_video = p.reference_ids.len();
            let start_audio = start_video + p.video_reference_ids.len();
            let start_text = start_audio + p.audio_reference_ids.len();
            let order = if i >= start_text {
                format!("文字 {}", i - start_text + 1)
            } else if i >= start_audio {
                format!("音频 {}", i - start_audio + 1)
            } else if i >= start_video {
                format!("视频 {} · 仅画面", i - start_video + 1)
            } else if p.video_mode == Some(VideoMode::FirstLastFrame) {
                if i == 0 {
                    "首帧".to_owned()
                } else {
                    "尾帧".to_owned()
                }
            } else {
                format!("参考 {}", i + 1)
            };
            let Some(src) = p.sources.iter().find(|s| s.node_id == *id) else {
                return format!("{order} · 节点 {id}");
            };
            let take = src.take_id.map_or_else(String::new, |take| {
                if take > 999_999 {
                    format!(" · 候选 #…{:06}", take % 1_000_000)
                } else {
                    format!(" · 候选 #{take}")
                }
            });
            format!("{order} · {} · {}{take}", src.label, src.title)
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Services,
    Models,
    Parameter(Parameter),
}

struct Provider {
    id: String,
    name: String,
    models: Vec<(String, String)>,
}

fn providers(catalogue: &Catalogue, preview: &GenerationPreview) -> Vec<Provider> {
    let kind = if preview.kind == "video" {
        Kind::Video
    } else {
        Kind::Image
    };
    catalogue
        .profiles()
        .iter()
        .filter_map(|p| {
            let capability = render::capability_for_request(
                catalogue,
                Some(&p.id),
                None,
                kind,
                preview.reference_ids.len(),
                preview.video_reference_ids.len(),
                preview.audio_reference_ids.len(),
                preview.video_mode,
            )
            .ok()?;
            if !p.enabled || !p.supports(capability) {
                return None;
            }
            let models = super::submit::eligible_models(p, capability)
                .into_iter()
                .map(|m| (m.id.clone(), m.display_name().to_string()))
                .collect();
            Some(Provider {
                id: p.id.clone(),
                name: p.name.clone(),
                models,
            })
        })
        .collect()
}

pub(in crate::studio) struct Dialog {
    key: ProposalKey,
    revision: u64,
    canvas_id: Id,
    thread_version: Option<u64>,
    preview: GenerationPreview,
    providers: Vec<Provider>,
    parameters: MediaTuple,
    original: MediaTuple,
    seed: Option<u32>,
    parameters_open: bool,
    wire_open: bool,
    limits: DynamicLimitsCache,
    constraints: Option<MediaConstraints>,
    service: Option<String>,
    model: Option<String>,
    prompt: TextEdit,
    review: Option<GenerationReview>,
    checked_at: Instant,
    error: Option<String>,
    menu: Option<Menu>,
}

impl Dialog {
    #[cfg(test)]
    pub(in crate::studio) fn plan(&self) -> Option<&GenerationReview> {
        self.review.as_ref()
    }

    fn new(key: ProposalKey, preview: GenerationPreview, session: &paida_core::Session) -> Self {
        let original = MediaTuple {
            seconds: preview.seconds,
            resolution: preview.resolution.clone(),
            aspect_ratio: preview.aspect_ratio.clone(),
            generate_audio: preview.generate_audio,
        };
        Self {
            key,
            revision: session.revision,
            canvas_id: session.board.active_canvas_id(),
            thread_version: session.director_current().map(|t| t.version),
            parameters: original.clone(),
            original,
            seed: preview.seed,
            parameters_open: false,
            wire_open: false,
            limits: DynamicLimitsCache::default(),
            constraints: None,
            providers: providers(&session.services, &preview),
            service: None,
            model: None,
            prompt: TextEdit::new(preview.prompt.clone()).with_return_inserts_newline(true),
            preview,
            review: None,
            checked_at: Instant::now(),
            error: None,
            menu: None,
        }
    }

    fn provider(&self) -> Option<&Provider> {
        self.providers
            .iter()
            .find(|p| Some(&p.id) == self.service.as_ref())
    }

    fn choose(&mut self, menu: Menu, id: String, session: &mut paida_core::Session) {
        self.menu = None;
        match menu {
            Menu::Services if self.service.as_deref() != Some(&id) => {
                self.service = Some(id);
                self.model = None;
                self.seed = None;
            }
            Menu::Models if self.model.as_deref() != Some(&id) => {
                self.model = Some(id);
                self.seed = None;
            }
            Menu::Parameter(field) => {
                if !field.set(&mut self.parameters, &id) {
                    return;
                }
            }
            _ => return,
        }
        self.invalidate(session);
        self.sync_constraints(&session.services);
    }

    pub(super) fn invalidate(&mut self, session: &mut paida_core::Session) {
        self.wire_open = false;
        if let Some(review) = self.review.take() {
            session.director_generation_discard(&review.plan_id);
        }
        self.error = None;
    }

    fn context_changed(&self, session: &paida_core::Session) -> bool {
        self.revision != session.revision
            || self.canvas_id != session.board.active_canvas_id()
            || session.director_current().is_none_or(|t| {
                t.id != self.key.thread_id || Some(t.version) != self.thread_version
            })
    }

    fn check(&mut self, session: &mut paida_core::Session) {
        self.invalidate(session);
        if self.context_changed(session) {
            self.error = Some("画布或对话已变化，请返回提案重新打开参数。".into());
            return;
        }
        self.menu = None;
        self.sync_constraints(&session.services);
        let choice = GenerationChoice {
            service_id: self.service.clone(),
            model: self.model.clone(),
            prompt: Some(self.prompt.text.clone()),
            parameters: self.parameter_override(),
        };
        self.checked_at = Instant::now();
        match session.director_generation_plan(
            self.key.thread_id,
            self.key.message_id,
            &self.key.call_id,
            choice,
        ) {
            Ok(review) => {
                self.service = Some(review.estimate.service_id.clone());
                self.model = review.estimate.model.clone();
                self.preview = review.preview.clone();
                if self.prompt.text != self.preview.prompt {
                    self.prompt = TextEdit::new(self.preview.prompt.clone())
                        .with_return_inserts_newline(true);
                }
                self.review = Some(review);
            }
            Err(err) => self.error = Some(crate::studio::tasks::sanitize_text(&err)),
        }
    }

    fn stale(&self, s: &Studio) -> Option<&'static str> {
        if self.context_changed(&s.session) {
            return Some("画布或对话已变化，请返回提案重新打开参数。");
        }
        let r = self.review.as_ref()?;
        if self.checked_at.elapsed() >= Duration::from_secs(r.expires_in_secs) {
            return Some("估价已过期，生成时会重新计算。");
        }
        if self.prompt.text != r.preview.prompt
            || self.seed.is_some_and(|v| r.preview.seed != Some(v))
            || self.parameters.aspect_ratio != r.preview.aspect_ratio
            || self.parameters.resolution != r.preview.resolution
            || self.parameters.seconds != r.preview.seconds
            || self.parameters.generate_audio != r.preview.generate_audio
            || self.service.as_deref() != Some(r.estimate.service_id.as_str())
            || self.model != r.estimate.model
        {
            return Some("生成参数已修改，生成时会重新检查。");
        }
        None
    }

    fn unknown_cost(review: &GenerationReview) -> bool {
        review
            .estimate
            .estimate
            .as_ref()
            .is_none_or(|q| !q.amount.is_finite() || q.amount < 0.)
    }
}

impl Studio {
    /// A new node inherits the submitted settings. Existing targets keep unsent edits.
    fn seed_director_draft(
        &mut self,
        id: Id,
        review: &GenerationReview,
        requested_seed: Option<u32>,
    ) {
        let estimate = &review.estimate;
        if review.preview.target_node_id.is_some()
            || estimate.node_id != id
            || self.draft.prefs_for(id).is_some()
        {
            return;
        }
        let prefs = self.draft.prefs_mut(id);
        prefs.service_id = Some(estimate.service_id.clone());
        prefs.model_id = estimate.model.clone();
        if estimate.workflow.is_some() {
            // A resolved size/seed belongs to this result. The reusable draft
            // retains only the standard fields requested in the proposal.
            prefs.aspect_ratio = review.preview.aspect_ratio.clone();
            prefs.resolution = review.preview.resolution.clone();
            prefs.seconds = review.preview.seconds;
            prefs.generate_audio = review.preview.generate_audio;
            prefs.seed = requested_seed;
        } else {
            prefs.aspect_ratio = estimate.aspect_ratio.clone();
            prefs.resolution = estimate.resolution.clone();
            prefs.seconds = estimate.seconds;
            prefs.generate_audio = estimate.generate_audio;
        }
        prefs.count = 1;
        prefs.video_reference_ids = estimate.video_reference_ids.clone();
        prefs.audio_reference_ids = estimate.audio_reference_ids.clone();
        if estimate.workflow.is_some() && review.preview.video_mode == Some(VideoMode::Reference) {
            prefs.image_reference_ids = Some(estimate.reference_ids.clone());
        }
        prefs.video_mode = review.preview.video_mode.unwrap_or_default();
        prefs.director_sources = estimate
            .reference_ids
            .iter()
            .chain(&estimate.video_reference_ids)
            .chain(&estimate.audio_reference_ids)
            .chain(&estimate.text_reference_ids)
            .copied()
            .collect();
        if prefs.video_mode == VideoMode::FirstLastFrame {
            prefs.keyframes = Some((
                estimate.reference_ids.first().copied(),
                estimate.reference_ids.get(1).copied(),
            ));
        }
    }

    /// The ordinary canvas review only accepts image nodes. Never drop a
    /// stage or video cover and silently send the remaining inputs instead.
    pub(in crate::studio) fn director_reuse_issue(&self, id: Id) -> Option<&'static str> {
        let prefs = self.draft.prefs_for(id)?;
        if prefs.director_sources.is_empty() {
            return None;
        }
        let uses_cover = |source: Id| {
            self.board
                .get(source)
                .is_some_and(|n| matches!(n.kind, Kind::Stage3D | Kind::Video))
        };
        if prefs.video_mode == VideoMode::FirstLastFrame
            && let Some((first, last)) = prefs.keyframes
        {
            for source in first.into_iter().chain(last) {
                if !self.board.has_link(source, id) {
                    return Some("原首尾帧连接已变化，请重新选择图片或回导演台准备提案。");
                }
                if uses_cover(source) {
                    return Some("首尾帧含封面，请回导演台重新提案，或在此更换为图片。");
                }
            }
            return None;
        }
        prefs
            .director_sources
            .iter()
            .any(|&source| {
                self.board.has_link(source, id)
                    && uses_cover(source)
                    && !prefs.video_reference_ids.contains(&source)
            })
            .then_some("参考含封面，请回导演台重新提案，或将封面连接换为图片。")
    }

    pub(in crate::studio) fn open_director_generation(
        &mut self,
        key: ProposalKey,
        preview: GenerationPreview,
        submit: bool,
    ) {
        if self.gen_ui.visible() || self.project_transition_pending() {
            return;
        }
        self.sync_text();
        self.deck.stop();
        self.reconcile();
        let mut dialog = Dialog::new(key, preview, &self.session);
        if submit {
            self.send_generation_dialog(dialog);
        } else {
            dialog.check(&mut self.session);
            self.gen_ui.generation = Some(dialog);
        }
    }

    fn submit_generation_settings(&mut self, key: &ProposalKey) {
        if self.project_transition_pending() {
            return;
        }
        let Some(dialog) = self.gen_ui.generation.as_ref() else {
            return;
        };
        if key != &dialog.key
            || dialog.parameters_open
            || dialog.wire_open
            || dialog.menu.is_some()
            || dialog.prompt.is_composing()
        {
            return;
        }
        if let Some(dialog) = self.gen_ui.generation.take() {
            self.send_generation_dialog(dialog);
        }
    }

    fn send_generation_dialog(&mut self, mut dialog: Dialog) {
        // Always bind the current choices on the same click. An expired estimate
        // or an edited prompt needs no additional interaction to refresh it.
        if dialog.review.is_none() || dialog.stale(self).is_some() {
            dialog.check(&mut self.session);
        }
        let Some(review) = dialog.review.as_ref() else {
            self.gen_ui.generation = Some(dialog);
            return;
        };
        if dialog.conflict().is_some() || dialog.stale(self).is_some() {
            self.gen_ui.generation = Some(dialog);
            return;
        }
        let key = &dialog.key;
        match self.session.director_generation_submit(
            key.thread_id,
            key.message_id,
            &key.call_id,
            &review.plan_id,
            true,
            Dialog::unknown_cost(review),
        ) {
            Ok(sent) => {
                self.seed_director_draft(sent.node_id, review, dialog.seed);
                self.director_generation_sent(dialog.key, sent.task_id);
            }
            Err(error) => {
                dialog.invalidate(&mut self.session);
                dialog.error = Some(crate::studio::tasks::sanitize_text(&error));
                self.gen_ui.generation = Some(dialog);
            }
        }
    }

    pub(super) fn generation_review_tick(&mut self, tx: &mut Tx) -> bool {
        let Some(dialog) = self.gen_ui.generation.as_ref() else {
            return false;
        };
        let Some(review) = dialog.review.as_ref() else {
            return false;
        };
        if let Some(problem) = dialog.stale(self) {
            let dialog = self.gen_ui.generation.as_mut().unwrap();
            dialog.invalidate(&mut self.session);
            if dialog.context_changed(&self.session) {
                dialog.error = Some(problem.into());
            }
            tx.instant();
            return true;
        }
        tx.wake_after(
            Duration::from_secs(review.expires_in_secs).saturating_sub(dialog.checked_at.elapsed()),
        );
        false
    }

    pub(super) fn generation_review_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(dialog) = self.gen_ui.generation.as_mut() else {
            return false;
        };
        if e.key != Key::Escape || dialog.prompt.is_composing() {
            return false;
        }
        if dialog.wire_open {
            dialog.wire_open = false;
            tx.focus("director-generation-wire-heading", true);
        } else if dialog.parameters_open {
            dialog.parameters_open = false;
        } else if dialog.menu.take().is_none() {
            self.close_service_dialog();
        }
        tx.instant();
        true
    }
}
