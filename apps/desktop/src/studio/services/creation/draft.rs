//! Every editor mode owns its ordered references and prompt. Switching modes
//! restores a draft without copying a still to the other frame or granting new
//! upload permission. Bytes are shared read-only with a review and its history.
use super::*;
use paida_core::render;
use paida_generation::CreationSpec;

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Shot {
    pub video_mode: VideoMode,
    pub missing: Option<MissingInputs>,
    pub refs: Vec<RefItem>,
    pub last_frame: Option<RefItem>,
    pub local_prompt: String,
    pub model_managed: bool,
    pub seed: Option<u32>,
}

pub(super) struct SavedDraft {
    shot: Shot,
    service: Option<String>,
    model: Option<String>,
    model_chosen: bool,
    params: GenParams,
    selected_history: Option<u64>,
}

impl Shot {
    pub(super) fn requested(&self, params: &GenParams) -> ShotParameters {
        ShotParameters {
            aspect_ratio: params.aspect_ratio.clone(),
            resolution: params.resolution.clone(),
            seconds: params.seconds,
            generate_audio: params.generate_audio,
            seed: self.seed,
            ..Default::default()
        }
    }

    pub fn ids(&self, kind: RefKind) -> Vec<u64> {
        self.refs
            .iter()
            .filter(|r| r.kind == kind)
            .map(|r| r.id)
            .collect()
    }

    pub fn bytes(&self, kind: RefKind) -> Vec<Vec<u8>> {
        self.refs
            .iter()
            .filter(|r| r.kind == kind)
            .map(|r| r.bytes.to_vec())
            .collect()
    }

    pub fn outbound_prompt(&self, typed: bool) -> Result<String, String> {
        if self.missing.is_some() {
            return Err("请补齐原镜头素材，或展开输入区清空素材".into());
        }
        let local = self.local_prompt.trim();
        let marked = render::has_image_mentions(local)
            || render::video_mentions(local).next().is_some()
            || render::audio_mentions(local).next().is_some();
        if marked && self.video_mode == VideoMode::FirstLastFrame {
            return Err("首尾帧已按角色绑定，请移除 @ 素材标记".into());
        }
        if !typed {
            return if marked {
                Err("当前模型不支持 @ 素材引用，请移除标记或更换模型".into())
            } else {
                Ok(local.into())
            };
        }
        render::workflow_prompt(
            local,
            &self.ids(RefKind::Image),
            &self.ids(RefKind::Video),
            &self.ids(RefKind::Audio),
        )
    }

    pub fn media(&self) -> render::CreationMedia {
        render::CreationMedia {
            first_frame: None,
            last_frame: self.last_frame.as_ref().map(|r| r.bytes.to_vec()),
            videos: self.bytes(RefKind::Video),
            audios: self.bytes(RefKind::Audio),
            image_roles: Vec::new(),
        }
    }
}

fn draft_key(mode: CreateMode, video: VideoMode) -> u8 {
    match (mode, video) {
        (CreateMode::Image, _) => 0,
        (_, VideoMode::Reference) => 1,
        (_, VideoMode::FirstLastFrame) => 2,
    }
}

impl CreationState {
    pub fn set_mode(&mut self, mode: CreateMode) {
        if mode == self.mode {
            return;
        }
        let next_video = self.last_video_mode;
        self.switch_draft(mode, next_video);
    }

    pub(super) fn has_draft(&self, mode: VideoMode) -> bool {
        self.saved.contains_key(&draft_key(CreateMode::Video, mode))
    }

    pub(super) fn set_video_mode(&mut self, mode: VideoMode) {
        if self.mode == CreateMode::Video && self.video_mode != mode {
            self.switch_draft(CreateMode::Video, mode);
        }
    }

    fn switch_draft(&mut self, mode: CreateMode, video: VideoMode) {
        self.stop_preview();
        let was = self.mode;
        let current_key = draft_key(was, self.video_mode);
        if was == CreateMode::Video {
            self.last_video_mode = self.video_mode;
        }
        let saved = SavedDraft {
            shot: self.snapshot(),
            service: self.selected_service_id.clone(),
            model: self.selected_model_id.clone(),
            model_chosen: self.model_chosen,
            params: self.params.clone(),
            selected_history: self.selected_history,
        };
        self.saved.insert(current_key, saved);
        self.mode = mode;
        self.popover = None;
        self.handoff_note = None;
        self.error = None;
        self.error_kind = None;
        self.status.clear();
        self.loading_reference = None;
        self.invalidate_quote();
        if let Some(d) = self.saved.remove(&draft_key(mode, video)) {
            self.restore_shot(d.shot);
            self.params = d.params;
            self.selected_service_id = d.service;
            self.selected_model_id = d.model;
            self.model_chosen = d.model_chosen;
            self.selected_history = d.selected_history;
            if let Some(size) = self.params.dimensions {
                self.custom_w = TextEdit::new(size.width.to_string());
                self.custom_h = TextEdit::new(size.height.to_string());
            }
        } else {
            self.fresh_draft();
            self.video_mode = if mode == CreateMode::Video {
                video
            } else {
                VideoMode::Reference
            };
            if was != mode {
                self.selected_service_id = None;
                self.selected_model_id = None;
                self.model_chosen = false;
            }
        }
    }

    pub(super) fn snapshot(&self) -> Shot {
        Shot {
            missing: self.missing,
            refs: self.refs.clone(),
            last_frame: self.last_frame.clone(),
            video_mode: self.video_mode,
            local_prompt: self.prompt.text.clone(),
            model_managed: self.model_managed,
            seed: self.seed,
        }
    }

    pub(super) fn restore_shot(&mut self, shot: Shot) {
        self.previews.get_mut().clear();
        self.missing = shot.missing;
        self.refs = shot.refs;
        self.last_frame = shot.last_frame;
        self.prompt = crate::studio::panel::media_editor(&shot.local_prompt);
        self.model_managed = shot.model_managed;
        self.seed = shot.seed;
        self.video_mode = shot.video_mode;
        if self.missing.is_some() {
            self.handoff_note = self.recovery_hint();
        }
    }

    pub(super) fn keyframes(&self) -> bool {
        self.mode == CreateMode::Video && self.video_mode == VideoMode::FirstLastFrame
    }

    pub(super) fn reference_count(&self, kind: RefKind) -> usize {
        self.refs.iter().filter(|r| r.kind == kind).count()
    }

    /// Only the legacy path treats a single image as image-to-video in
    /// reference mode. Typed models always resolve via the shared planner.
    pub fn active_capability(&self) -> Capability {
        if let Some(missing) = self.missing {
            return missing.capability;
        }
        let images = self.reference_count(RefKind::Image);
        match self.mode {
            CreateMode::Image if images == 0 => Capability::Image,
            CreateMode::Image => Capability::Edit,
            CreateMode::Video if self.keyframes() && self.last_frame.is_some() => {
                Capability::FirstLastFrame
            }
            CreateMode::Video if self.keyframes() => Capability::ImageToVideo,
            CreateMode::Video if self.refs.is_empty() => Capability::Video,
            CreateMode::Video if self.model_managed => Capability::ReferenceToVideo,
            CreateMode::Video if self.refs.len() == 1 && images == 1 => Capability::ImageToVideo,
            CreateMode::Video => Capability::ReferenceToVideo,
        }
    }

    pub(super) fn branch(&self, p: &Profile, model: &str) -> Capability {
        let requested = self.active_capability();
        shot_ui::editing_capability(
            p,
            model,
            (self.mode == CreateMode::Video).then_some(self.video_mode),
            requested,
        )
    }

    pub(super) fn counts(&self) -> shot_ui::Counts {
        shot_ui::Counts {
            images: self.reference_count(RefKind::Image) + usize::from(self.last_frame.is_some()),
            videos: self.reference_count(RefKind::Video),
            audios: self.reference_count(RefKind::Audio),
        }
    }

    pub(super) fn spec(&self, p: &Profile, model: &str) -> Option<CreationSpec> {
        self.counts().spec(p, model, self.branch(p, model))
    }

    pub(super) fn values(&self) -> ShotParameters {
        shot_ui::parameters(self.tuple(), self.seed)
    }

    fn set_values(&mut self, values: ShotParameters) {
        self.seed = values.seed;
        self.params.dimensions = None;
        self.params.seconds = values.seconds;
        self.params.generate_audio = values.generate_audio;
        self.params.aspect_ratio = values.aspect_ratio;
        self.params.resolution = values.resolution;
        self.params.count = 1;
        self.error = None;
        self.error_kind = None;
        self.invalidate_quote();
    }

    pub(super) fn reconcile_spec(&mut self, p: &Profile, model: &str) {
        if !self.model_managed {
            // Discard the legacy editor's synthetic 1:1 or 16:9 / 5s defaults.
            self.model_managed = true;
            self.set_values(ShotParameters::default());
        }
        self.params.capability = self.branch(p, model);
        if !p.supports_model_route(model, self.params.capability) {
            self.error = Some("当前模型不支持此模式，请调整素材、选择其他模式或更换模型".into());
        }
    }
}

impl Studio {
    pub(super) fn set_creation_values(&mut self, values: ShotParameters) {
        self.gen_ui.creation.set_values(values);
        self.refresh_creation_quote();
    }

    pub(super) fn choose_video_mode(&mut self, mode: VideoMode) {
        let cs = &mut self.gen_ui.creation;
        cs.popover = None;
        cs.set_video_mode(mode);
        self.reconcile_creation_selection();
        self.refresh_creation_quote();
    }
}

impl StandaloneRecoverable {
    pub(super) fn recovered_draft(&self) -> (GenParams, Option<Shot>) {
        let mut params = if self.mode == CreateMode::Video {
            GenParams::video_default()
        } else {
            GenParams::image_default()
        };
        params.capability = self.capability;
        let mut shot = self
            .shot
            .clone()
            .unwrap_or_else(|| Shot::from_journal(self.capability, &self.prompt, None));
        let Some(plan) = &self.workflow else {
            return (params, Some(shot));
        };
        params.dimensions = None;
        if let Some(requested) = &self.requested {
            params.aspect_ratio = requested.aspect_ratio.clone();
            params.resolution = requested.resolution.clone();
            params.seconds = requested.seconds;
            params.generate_audio = requested.generate_audio;
        } else {
            // Historical records did not preserve the operator's sparse intent.
            // Keep only their public output fields for a compatible retake.
            params.aspect_ratio = plan.aspect_ratio.clone();
            params.resolution = plan.resolution.clone();
            params.seconds = plan.seconds;
            params.generate_audio = plan.generate_audio;
        }
        shot.model_managed = true;
        shot.seed = self.requested.as_ref().and_then(|v| v.seed).or(shot.seed);
        (params, Some(shot))
    }
}
