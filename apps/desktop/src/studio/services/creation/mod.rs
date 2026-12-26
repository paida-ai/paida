//! Standalone image & video generation workspace.
//! Results stay in a controlled temporary directory (cleaned up on drop) and
//! only enter a project via `Studio::commit_command` when the user clicks "添加到画布".
mod handoff;
mod history;
mod input;
mod page;
mod popovers;
mod runner;

use super::discovery;
use super::media_options::{DynamicLimitsCache, MediaConstraints, MediaTuple, QuoteKey};
use super::{CreateMode, Studio};
use paida_feature_connect::{PickerModality, PickerState, QuoteState};
use paida_generation::{
    Capability, Dimensions, Driver, ErrorKind, GenParams, ModelEntry, ModelModality, Profile,
    ReconcileIntent, reconcile_params,
};
use rune::TextEdit;
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool, mpsc::Receiver},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio) enum CreatePopover {
    Mode,
    Model,
    Ratio,
    Count,
    Duration,
    CanvasRef,
}

#[derive(Clone)]
pub(in crate::studio) struct RefItem {
    #[allow(dead_code)]
    pub id: u64,
    #[allow(dead_code)]
    pub label: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone)]
pub(in crate::studio) struct HistoryEntry {
    pub id: u64,
    pub mode: CreateMode,
    pub prompt: String,
    pub service_id: String,
    pub model_id: String,
    pub params: GenParams,
    pub temp_path: Option<PathBuf>,
    pub poster_path: Option<PathBuf>,
    pub extension: &'static str,
    pub byte_len: usize,
    pub status: HistoryStatus,
    pub error: Option<String>,
    pub error_kind: Option<ErrorKind>,
    pub handed_off_node: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio) enum HistoryStatus {
    Succeeded,
    Failed,
    Cancelled,
}

pub(in crate::studio) struct ActiveJob {
    pub id: u64,
    pub journal_id: u64,
    pub mode: CreateMode,
    pub prompt: String,
    pub service_id: String,
    pub model_id: String,
    pub params: GenParams,
    pub stop: Arc<AtomicBool>,
    rx: Receiver<runner::JobEvent>,
    pub stage: String,
    pub percent: Option<u8>,
    pub external_id: Option<String>,
}

#[derive(Clone)]
pub(in crate::studio) struct StandaloneRecoverable {
    pub task_id: u64,
    pub mode: CreateMode,
    pub capability: Capability,
    pub prompt: String,
    pub service_id: String,
    pub model_id: String,
    pub external_id: String,
    pub message: String,
}

#[derive(Clone)]
pub(in crate::studio) struct FrozenCreationReview {
    pub service_id: String,
    pub service_name: String,
    pub model_id: String,
    pub capability: Capability,
    pub params: GenParams,
    pub seed: Option<u32>,
    pub quote: QuoteState,
    pub prompt: String,
    pub ref_count: usize,
    pub has_last_frame: bool,
}

pub(in crate::studio) struct CreationState {
    pub mode: CreateMode,
    pub prompt: TextEdit,
    pub model_search: TextEdit,
    pub custom_w: TextEdit,
    pub custom_h: TextEdit,
    pub lock_aspect: bool,
    pub selected_service_id: Option<String>,
    pub selected_model_id: Option<String>,
    pub params: GenParams,
    pub sidebar_open: bool,
    pub expanded_input: bool,
    pub ref_filter: usize,
    pub popover: Option<CreatePopover>,
    pub guide_offset: usize,
    pub refs: Vec<RefItem>,
    pub last_frame: Option<RefItem>,
    pub next_id: u64,
    pub history: Vec<HistoryEntry>,
    pub selected_history: Option<u64>,
    pub active_job: Option<ActiveJob>,
    pub recoverable: Vec<StandaloneRecoverable>,
    pub recovering: BTreeMap<u64, (Arc<AtomicBool>, Receiver<runner::RecoverEvent>)>,
    pub standalone_loaded: bool,
    pub confirm_open: bool,
    pub quote: QuoteState,
    pub(super) quote_key: Option<QuoteKey>,
    pub(super) dynamic_cache: DynamicLimitsCache,
    pub(super) frozen_review: Option<FrozenCreationReview>,
    pub quote_evals: u64,
    pub status: String,
    pub error: Option<String>,
    pub error_kind: Option<ErrorKind>,
    pub temp_dir: PathBuf,
    pub handoff_note: Option<String>,
}

impl Default for CreationState {
    fn default() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "paida-create-{}-{}",
            std::process::id(),
            paida_core::project::uid()
        ));
        Self {
            mode: CreateMode::Image,
            prompt: TextEdit::new(""),
            model_search: TextEdit::new(""),
            custom_w: TextEdit::new("1536"),
            custom_h: TextEdit::new("1536"),
            lock_aspect: true,
            selected_service_id: None,
            selected_model_id: None,
            params: GenParams::image_default(),
            sidebar_open: true,
            expanded_input: false,
            ref_filter: 0,
            popover: None,
            guide_offset: 0,
            refs: Vec::new(),
            last_frame: None,
            next_id: 1,
            history: Vec::new(),
            selected_history: None,
            active_job: None,
            recoverable: Vec::new(),
            recovering: BTreeMap::new(),
            standalone_loaded: false,
            confirm_open: false,
            quote: QuoteState::NotApplicable,
            quote_key: None,
            dynamic_cache: DynamicLimitsCache::default(),
            frozen_review: None,
            quote_evals: 0,
            status: String::new(),
            error: None,
            error_kind: None,
            temp_dir: dir,
            handoff_note: None,
        }
    }
}

impl Drop for CreationState {
    fn drop(&mut self) {
        if let Some(job) = self.active_job.take() {
            job.stop.store(true, std::sync::atomic::Ordering::Release);
        }
        let _ = fs::remove_dir_all(&self.temp_dir);
    }
}

impl CreationState {
    pub fn set_mode(&mut self, mode: CreateMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.popover = None;
        self.error = None;
        self.error_kind = None;
        self.handoff_note = None;
        if let Some(sel) = self.selected_history
            && self
                .history
                .iter()
                .find(|e| e.id == sel)
                .is_some_and(|e| e.mode != mode)
        {
            self.selected_history = None;
        }
        if let Some(sel) = self.selected_history
            && self
                .active_job
                .as_ref()
                .is_some_and(|j| j.id == sel && j.mode != mode)
        {
            self.selected_history = None;
        }
        self.params = match mode {
            CreateMode::Image => GenParams::image_default(),
            CreateMode::Video => GenParams::video_default(),
        };
        if mode == CreateMode::Image {
            self.last_frame = None;
        }
        self.selected_model_id = None;
        self.invalidate_quote();
    }

    pub fn fresh_draft(&mut self) {
        self.prompt = TextEdit::new("");
        self.refs.clear();
        self.last_frame = None;
        self.popover = None;
        self.error = None;
        self.error_kind = None;
        self.handoff_note = None;
        self.selected_history = None;
        self.invalidate_quote();
        self.params = match self.mode {
            CreateMode::Image => GenParams::image_default(),
            CreateMode::Video => GenParams::video_default(),
        };
    }

    pub(super) fn invalidate_quote(&mut self) {
        self.quote = QuoteState::NotApplicable;
        self.quote_key = None;
        self.frozen_review = None;
    }

    pub(super) fn tuple(&self) -> MediaTuple {
        MediaTuple {
            seconds: self.params.seconds,
            resolution: self.params.resolution.clone(),
            aspect_ratio: self.params.aspect_ratio.clone(),
            generate_audio: self.params.generate_audio,
        }
    }

    fn apply_tuple(&mut self, tuple: MediaTuple, constraints: &MediaConstraints) {
        self.params.seconds = tuple.seconds;
        self.params.resolution = tuple.resolution;
        self.params.aspect_ratio = tuple.aspect_ratio;
        self.params.generate_audio = if constraints.supports_audio_toggle {
            tuple.generate_audio
        } else {
            None
        };
        if !constraints.is_video
            && let (Some(r), Some(res)) = (
                self.params.aspect_ratio.as_deref(),
                self.params.resolution.as_deref(),
            )
            && let Some(d) = constraints.dimensions_for(r, res)
        {
            self.params.dimensions = Some(d);
            self.custom_w = TextEdit::new(d.width.to_string());
            self.custom_h = TextEdit::new(d.height.to_string());
        }
    }

    pub(super) fn cached_quote_for(
        &self,
        profile: &Profile,
        model_id: &str,
        cap: Capability,
        image_count: usize,
    ) -> Option<&QuoteState> {
        let key = QuoteKey::new(profile, model_id, cap, &self.tuple(), image_count, false);
        (self.quote_key.as_ref() == Some(&key)).then_some(&self.quote)
    }

    pub fn active_capability(&self) -> Capability {
        match self.mode {
            CreateMode::Image => {
                if self.refs.is_empty() {
                    Capability::Image
                } else {
                    Capability::Edit
                }
            }
            CreateMode::Video => {
                if self.last_frame.is_some() && !self.refs.is_empty() {
                    Capability::FirstLastFrame
                } else if self.refs.len() > 1 {
                    Capability::ReferenceToVideo
                } else if !self.refs.is_empty() {
                    Capability::ImageToVideo
                } else {
                    Capability::Video
                }
            }
        }
    }

    pub fn sync_custom_dims(&mut self) {
        let w = self.custom_w.text.trim().parse::<u32>().ok();
        let h = self.custom_h.text.trim().parse::<u32>().ok();
        if let (Some(width), Some(height)) = (w, h)
            && (Dimensions { width, height }).checked().is_ok()
        {
            self.params.dimensions = Some(Dimensions { width, height });
        }
    }

    pub fn select_model(&mut self, service_id: String, model: &ModelEntry, profile: &Profile) {
        self.selected_service_id = Some(service_id);
        self.selected_model_id = Some(model.id.clone());
        let mut next = reconcile_params(&self.params, model, ReconcileIntent::Select);
        let desired_cap = self.active_capability();
        if model.capabilities.contains(&desired_cap) {
            next.capability = desired_cap;
        } else if self.mode == CreateMode::Image && !next.capability.video() {
            next.capability =
                if !self.refs.is_empty() && model.capabilities.contains(&Capability::Edit) {
                    Capability::Edit
                } else if model.capabilities.contains(&Capability::Image) {
                    Capability::Image
                } else {
                    next.capability
                };
        }
        let dyn_limits = self
            .dynamic_cache
            .ensure(profile, &model.id, next.capability);
        let constraints =
            MediaConstraints::build(profile, model, next.capability, Some(dyn_limits));
        self.params = next;
        let tuple = constraints.reconcile_tuple(self.tuple(), profile.seconds, false);
        self.apply_tuple(tuple, &constraints);
        if let Some(d) = self.params.dimensions {
            self.custom_w = TextEdit::new(d.width.to_string());
            self.custom_h = TextEdit::new(d.height.to_string());
        }
        self.popover = None;
        self.error = None;
        self.invalidate_quote();
    }

    pub fn restore_entry(&mut self, entry: &HistoryEntry) {
        self.mode = entry.mode;
        self.prompt = TextEdit::new(&entry.prompt);
        self.selected_service_id = Some(entry.service_id.clone());
        self.selected_model_id = Some(entry.model_id.clone());
        // Never silently rewrite historical parameters on restore.
        let mut stub = ModelEntry::new(
            entry.model_id.clone(),
            match entry.mode {
                CreateMode::Image => ModelModality::Image,
                CreateMode::Video => ModelModality::Video,
            },
        );
        stub.label = entry.model_id.clone();
        stub.capabilities = vec![entry.params.capability];
        self.params = reconcile_params(&entry.params, &stub, ReconcileIntent::Restore);
        if let Some(d) = self.params.dimensions {
            self.custom_w = TextEdit::new(d.width.to_string());
            self.custom_h = TextEdit::new(d.height.to_string());
        }
        self.error = None;
        self.invalidate_quote();
        self.status = "已按历史原参数恢复，未发起请求".into();
    }
}

pub(super) fn resolve_selection<'a>(s: &'a Studio) -> Option<(&'a Profile, ModelEntry)> {
    let cs = &s.gen_ui.creation;
    let picker_mod = match cs.mode {
        CreateMode::Image => PickerModality::Image,
        CreateMode::Video => PickerModality::Video,
    };
    let cap = cs.active_capability();
    if let Some(sid) = cs.selected_service_id.as_deref()
        && let Some(p) = s
            .session
            .services
            .profiles()
            .iter()
            .find(|p| p.id == sid && p.enabled)
    {
        if let Some(mid) = cs.selected_model_id.as_deref()
            && let Some(m) = p.find_model(mid)
            && discovery::project_model(&m).matches_modality(picker_mod)
        {
            return Some((p, m));
        }
        if let Some(m) = p
            .effective_models()
            .into_iter()
            .find(|m| discovery::project_model(m).matches_modality(picker_mod))
        {
            return Some((p, m));
        }
    }
    if let Ok(p) = s.session.services.resolve(cap, None)
        && let Some(m) = p.models_for(cap).into_iter().next()
    {
        return Some((p, m));
    }
    let projected = discovery::project_providers(&s.session.services);
    let groups = PickerState::default().groups_for_modality(&projected, picker_mod);
    let first = groups.first()?;
    let model_id = first.models.first()?.id.as_str();
    let profile = s
        .session
        .services
        .profiles()
        .iter()
        .find(|p| p.id == first.provider.id && p.enabled)?;
    let model = profile
        .effective_models()
        .into_iter()
        .find(|m| m.id == model_id && discovery::project_model(m).matches_modality(picker_mod))?;
    Some((profile, model))
}

pub(super) fn render(s: &Studio, w: f32, h: f32) -> rune::El {
    page::render(s, w, h)
}

impl Studio {
    pub(super) fn creation_tick(&mut self, tx: &mut rune::Tx) -> bool {
        let prev = self.gen_ui.creation.history.first().map(|e| e.id);
        let changed = runner::tick(self, tx);
        let next = self.gen_ui.creation.history.first().map(|e| e.id);
        if next != prev && next.is_some() {
            self.gen_ui.creation.selected_history = next;
        }
        changed
    }

    /// Pump background standalone generation events (used by headless tests).
    pub fn poll_creation_events(&mut self) -> bool {
        let prev = self.gen_ui.creation.history.first().map(|e| e.id);
        let changed = runner::poll_now(self);
        let next = self.gen_ui.creation.history.first().map(|e| e.id);
        if next != prev && next.is_some() {
            self.gen_ui.creation.selected_history = next;
        }
        changed
    }

    pub(in crate::studio) fn open_creation(&mut self, mode: CreateMode) {
        if !self.leave_stage_editor() {
            return;
        }
        self.sync_text();
        self.bridge.menu = false;
        self.tasks_menu = false;
        self.tasks_filter_node = None;
        self.deck.stop();
        self.reconcile();
        self.ensure_standalone_journal_loaded();
        self.gen_ui.creation.sidebar_open = !self.shell.history_collapsed;
        self.gen_ui.creation.set_mode(mode);
        self.gen_ui.open_page(mode);
        self.reconcile_creation_selection();
        self.refresh_creation_quote();
    }

    pub(super) fn reconcile_creation_selection(&mut self) {
        let Some((profile, model)) = resolve_selection(self).map(|(p, m)| (p.clone(), m)) else {
            self.gen_ui.creation.invalidate_quote();
            return;
        };
        let desired_cap = self.gen_ui.creation.active_capability();
        let cap = if model.capabilities.contains(&desired_cap) {
            desired_cap
        } else {
            model.capabilities[0]
        };
        let cs = &mut self.gen_ui.creation;
        cs.params.capability = cap;
        let dyn_limits = cs.dynamic_cache.ensure(&profile, &model.id, cap);
        let constraints = MediaConstraints::build(&profile, &model, cap, Some(dyn_limits));
        if constraints.dynamic_error.is_none() {
            let preserve_auto = cs.params.aspect_ratio.is_none();
            let tuple = constraints.reconcile_tuple(cs.tuple(), profile.seconds, preserve_auto);
            cs.apply_tuple(tuple, &constraints);
        }
    }

    pub(super) fn select_creation_model(&mut self, service_id: String, model_id: String) {
        let found = self
            .session
            .services
            .profiles()
            .iter()
            .find(|p| p.id == service_id && p.enabled)
            .and_then(|p| p.find_model(&model_id).map(|m| (p.clone(), m)));
        if let Some((profile, model)) = found {
            self.gen_ui
                .creation
                .select_model(service_id, &model, &profile);
            self.refresh_creation_quote();
        }
    }

    pub(super) fn apply_creation_duration(&mut self, seconds: u32) {
        let Some((profile, model)) = resolve_selection(self).map(|(p, m)| (p.clone(), m)) else {
            self.gen_ui.creation.params.seconds = Some(seconds);
            self.gen_ui.creation.popover = None;
            return;
        };
        let cap = if model
            .capabilities
            .contains(&self.gen_ui.creation.active_capability())
        {
            self.gen_ui.creation.active_capability()
        } else {
            model.capabilities[0]
        };
        let cs = &mut self.gen_ui.creation;
        let dyn_limits = cs.dynamic_cache.ensure(&profile, &model.id, cap);
        let constraints = MediaConstraints::build(&profile, &model, cap, Some(dyn_limits));
        let preserve_auto = cs.params.aspect_ratio.is_none();
        let next = constraints.apply_duration(cs.tuple(), seconds, preserve_auto);
        cs.apply_tuple(next, &constraints);
        cs.popover = None;
        cs.error = None;
        cs.invalidate_quote();
        self.refresh_creation_quote();
    }

    pub(super) fn apply_creation_resolution(&mut self, resolution: Option<String>) {
        let Some((profile, model)) = resolve_selection(self).map(|(p, m)| (p.clone(), m)) else {
            self.gen_ui.creation.params.resolution = resolution;
            return;
        };
        let cap = if model
            .capabilities
            .contains(&self.gen_ui.creation.active_capability())
        {
            self.gen_ui.creation.active_capability()
        } else {
            model.capabilities[0]
        };
        let cs = &mut self.gen_ui.creation;
        let dyn_limits = cs.dynamic_cache.ensure(&profile, &model.id, cap);
        let constraints = MediaConstraints::build(&profile, &model, cap, Some(dyn_limits));
        let preserve_auto = cs.params.aspect_ratio.is_none();
        let next = constraints.apply_resolution(cs.tuple(), resolution, preserve_auto);
        cs.apply_tuple(next, &constraints);
        cs.error = None;
        cs.invalidate_quote();
        self.refresh_creation_quote();
    }

    pub(super) fn apply_creation_ratio(&mut self, ratio: Option<String>) {
        let Some((profile, model)) = resolve_selection(self).map(|(p, m)| (p.clone(), m)) else {
            self.gen_ui.creation.params.aspect_ratio = ratio;
            return;
        };
        let cap = if model
            .capabilities
            .contains(&self.gen_ui.creation.active_capability())
        {
            self.gen_ui.creation.active_capability()
        } else {
            model.capabilities[0]
        };
        let cs = &mut self.gen_ui.creation;
        let dyn_limits = cs.dynamic_cache.ensure(&profile, &model.id, cap);
        let constraints = MediaConstraints::build(&profile, &model, cap, Some(dyn_limits));
        let preserve_auto = ratio.is_none();
        let next = constraints.apply_ratio(cs.tuple(), ratio, preserve_auto);
        cs.apply_tuple(next, &constraints);
        cs.error = None;
        cs.invalidate_quote();
        self.refresh_creation_quote();
    }

    pub(super) fn toggle_creation_audio(&mut self) {
        let Some((profile, model)) = resolve_selection(self).map(|(p, m)| (p.clone(), m)) else {
            return;
        };
        let cap = if model
            .capabilities
            .contains(&self.gen_ui.creation.active_capability())
        {
            self.gen_ui.creation.active_capability()
        } else {
            model.capabilities[0]
        };
        let cs = &mut self.gen_ui.creation;
        let dyn_limits = cs.dynamic_cache.ensure(&profile, &model.id, cap);
        let constraints = MediaConstraints::build(&profile, &model, cap, Some(dyn_limits));
        if constraints.supports_audio_toggle {
            let cur = cs.params.generate_audio.unwrap_or(false);
            cs.params.generate_audio = Some(!cur);
            cs.error = None;
            cs.invalidate_quote();
            self.refresh_creation_quote();
        }
    }

    pub(super) fn on_creation_refs_changed(&mut self) {
        if self.gen_ui.creation.refs.is_empty() {
            self.gen_ui.creation.last_frame = None;
        }
        let new_cap = self.gen_ui.creation.active_capability();
        // If current explicit model cannot serve the new capability, switch cleanly.
        let keep_model = self
            .gen_ui
            .creation
            .selected_service_id
            .as_deref()
            .zip(self.gen_ui.creation.selected_model_id.as_deref())
            .is_some_and(|(sid, mid)| {
                self.session
                    .services
                    .profiles()
                    .iter()
                    .find(|p| p.id == sid && p.enabled && p.supports(new_cap))
                    .and_then(|p| p.find_model_for(mid, new_cap))
                    .is_some()
            });
        if !keep_model {
            self.gen_ui.creation.selected_model_id = None;
            let keep_svc = self
                .gen_ui
                .creation
                .selected_service_id
                .as_deref()
                .is_some_and(|sid| {
                    self.session
                        .services
                        .profiles()
                        .iter()
                        .any(|p| p.id == sid && p.enabled && p.supports(new_cap))
                });
            if !keep_svc {
                self.gen_ui.creation.selected_service_id = None;
            }
        }
        self.gen_ui.creation.invalidate_quote();
        self.reconcile_creation_selection();
        self.refresh_creation_quote();
    }

    pub(super) fn refresh_creation_quote(&mut self) {
        let Some((profile, model)) = resolve_selection(self).map(|(p, m)| (p.clone(), m)) else {
            self.gen_ui.creation.invalidate_quote();
            return;
        };
        let desired_cap = self.gen_ui.creation.active_capability();
        let cap = if model.capabilities.contains(&desired_cap) {
            desired_cap
        } else {
            model.capabilities[0]
        };
        let cs = &mut self.gen_ui.creation;
        let image_count = cs.refs.len() + usize::from(cs.last_frame.is_some());
        let key = QuoteKey::new(&profile, &model.id, cap, &cs.tuple(), image_count, false);
        if cs.quote_key.as_ref() == Some(&key) {
            return;
        }
        let dyn_limits = cs.dynamic_cache.ensure(&profile, &model.id, cap);
        let constraints = MediaConstraints::build(&profile, &model, cap, Some(dyn_limits));
        if profile.driver == Driver::Plugin {
            cs.quote_evals = cs.quote_evals.saturating_add(1);
        }
        cs.quote = discovery::evaluate_quote(
            &profile,
            &model.id,
            cap,
            cs.params.aspect_ratio.as_deref(),
            cs.params.resolution.as_deref(),
            if cap.video() {
                cs.params.seconds.or(profile.seconds)
            } else {
                None
            },
            if constraints.supports_audio_toggle {
                cs.params.generate_audio
            } else {
                None
            },
            image_count,
        );
        cs.quote_key = Some(key);
    }

    pub(in crate::studio) fn ensure_standalone_journal_loaded(&mut self) {
        if !self.gen_ui.creation.standalone_loaded {
            self.gen_ui.creation.standalone_loaded = true;
            runner::load_standalone_journal(self);
        }
    }

    pub(in crate::studio) fn reconcile_standalone_task(&mut self, task_id: u64) {
        runner::start_standalone_reconcile(self, task_id);
    }

    pub(in crate::studio) fn dismiss_standalone_task(&mut self, task_id: u64) {
        runner::dismiss_standalone(self, task_id);
    }

    pub(super) fn begin_creation_review(&mut self) {
        let cs = &mut self.gen_ui.creation;
        cs.sync_custom_dims();
        cs.popover = None;
        cs.error = None;
        cs.error_kind = None;
        cs.frozen_review = None;
        if cs.active_job.is_some() {
            return;
        }
        let prompt = cs.prompt.text.trim().to_owned();
        if prompt.is_empty() {
            cs.error = Some("请先输入创作提示词".into());
            return;
        }
        let Some((profile, model)) = resolve_selection(self).map(|(p, m)| (p.clone(), m)) else {
            self.gen_ui.creation.error = Some("尚未配置可用的外部生成服务，请前往设置添加".into());
            return;
        };
        let desired_cap = self.gen_ui.creation.active_capability();
        let cap = if model.capabilities.contains(&desired_cap) {
            desired_cap
        } else {
            model.capabilities[0]
        };
        let model_id = model.id.clone();
        let dyn_limits = self
            .gen_ui
            .creation
            .dynamic_cache
            .ensure(&profile, &model_id, cap)
            .clone();
        let constraints = MediaConstraints::build(&profile, &model, cap, Some(&dyn_limits));
        if let Some(err) = constraints.dynamic_error.clone() {
            self.gen_ui.creation.error = Some(err);
            self.gen_ui.creation.error_kind = Some(ErrorKind::Rejected);
            return;
        }
        let tuple = self.gen_ui.creation.tuple();
        if !constraints.is_valid_tuple(&tuple) {
            self.gen_ui.creation.error = Some("所选参数组合不受当前模型支持，请调整后重试".into());
            self.gen_ui.creation.error_kind = Some(ErrorKind::Rejected);
            return;
        }
        let generate_audio = if constraints.supports_audio_toggle {
            tuple.generate_audio
        } else {
            None
        };
        let model_override = super::submit::explicit_model_id(&profile, &model_id);
        let extras = paida_generation::RequestExtras {
            model_override,
            aspect_ratio: tuple.aspect_ratio.clone(),
            resolution: tuple.resolution.clone(),
            generate_audio,
            last_frame: self
                .gen_ui
                .creation
                .last_frame
                .as_ref()
                .map(|r| r.bytes.clone()),
            idempotency_key: None,
        };
        let ref_count = self.gen_ui.creation.refs.len();
        let has_last_frame = self.gen_ui.creation.last_frame.is_some();
        let max_allowed =
            constraints.max_inputs_for(tuple.aspect_ratio.as_deref(), tuple.resolution.as_deref());
        let total_refs = ref_count + usize::from(has_last_frame);
        if total_refs > max_allowed {
            self.gen_ui.creation.error = Some(format!(
                "当前模型或规格最多支持 {max_allowed} 张参考图，已选择 {total_refs} 张"
            ));
            self.gen_ui.creation.error_kind = Some(ErrorKind::Rejected);
            return;
        }
        if let Err(err) = paida_generation::validate_inputs_with(
            &profile,
            cap,
            &prompt,
            ref_count,
            self.gen_ui.creation.params.dimensions,
            if cap.video() { tuple.seconds } else { None },
            Some(&extras),
        ) {
            self.gen_ui.creation.error = Some(err);
            self.gen_ui.creation.error_kind = Some(ErrorKind::Rejected);
            return;
        }
        self.gen_ui.creation.params.capability = cap;
        self.gen_ui.creation.params.generate_audio = generate_audio;
        self.refresh_creation_quote();
        let seed = (profile.driver != Driver::Openai)
            .then_some((paida_core::project::uid() % 2_147_483_647) as u32);
        let cs = &mut self.gen_ui.creation;
        cs.frozen_review = Some(FrozenCreationReview {
            service_id: profile.id.clone(),
            service_name: profile.name.clone(),
            model_id,
            capability: cap,
            params: cs.params.clone(),
            seed,
            quote: cs.quote.clone(),
            prompt,
            ref_count,
            has_last_frame,
        });
        cs.confirm_open = true;
    }

    pub(super) fn confirm_creation_submit(&mut self, tx: &mut rune::Tx) {
        runner::start(self, tx);
        if let Some(job) = &self.gen_ui.creation.active_job {
            self.gen_ui.creation.selected_history = Some(job.id);
        }
    }

    pub(in crate::studio) fn stop_creation_job(&mut self) {
        if let Some(job) = &mut self.gen_ui.creation.active_job {
            job.stop.store(true, std::sync::atomic::Ordering::Release);
            job.stage = "正在停止等待，外部任务请自行核对".into();
        }
    }

    pub(super) fn send_creation_to_canvas(&mut self, entry_id: u64) {
        let Some(entry) = self
            .gen_ui
            .creation
            .history
            .iter()
            .find(|e| e.id == entry_id)
            .cloned()
        else {
            return;
        };
        match handoff::send_to_canvas(self, &entry) {
            Ok(node_id) => {
                if let Some(slot) = self
                    .gen_ui
                    .creation
                    .history
                    .iter_mut()
                    .find(|e| e.id == entry_id)
                {
                    slot.handed_off_node = Some(node_id);
                }
                self.gen_ui.creation.handoff_note =
                    Some(format!("已添加到画布（节点 #{node_id}）"));
            }
            Err(err) => {
                self.gen_ui.creation.error = Some(err);
            }
        }
    }
}
