//! Thin desktop host adapter composing `paida_feature_audio` with `Studio`.
//! Bridges real core `Kind::Audio` assets, catalog metadata, native WAV export/reveal,
//! and typed `Operation::parse("audio_plan" | "audio_generate", ...)` requests.
use super::*;
use crate::canvas::{Id, Node};
use paida_core::audio::is_safe_audio_path;
use paida_feature_audio::{
    self as feat, AudioAction, AudioAssetView, AudioCapabilityKind, AudioCatalogModel,
    AudioCatalogProvider, AudioEngine, AudioGenDraft, AudioHost, AudioNodeView, AudioPlanSummary,
    AudioRequest, AudioStatus,
};
use paida_generation::{Capability, Catalogue};
use paida_kernel::{HostEvent, HostFeedback};
use paida_service::{Access, Operation, dispatch::Request};
use rune::FileDialogOptions;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct AudioState {
    pub engine: AudioEngine,
    pub draft: Option<AudioGenDraft>,
    pub catalog: Vec<AudioCatalogProvider>,
    request_seq: u64,
    import_pending: Option<Id>,
    export_pending: Option<Id>,
    reveal_pending: Option<Id>,
    copy_pending: Option<Id>,
}

fn to_gen_cap(cap: Capability) -> Option<AudioCapabilityKind> {
    match cap {
        Capability::Speech => Some(AudioCapabilityKind::Speech),
        Capability::Music => Some(AudioCapabilityKind::Music),
        Capability::SoundEffect => Some(AudioCapabilityKind::SoundEffect),
        _ => None,
    }
}

fn build_catalog(catalogue: &Catalogue) -> Vec<AudioCatalogProvider> {
    let mut providers = Vec::new();
    for profile in catalogue.profiles() {
        if !profile.enabled {
            continue;
        }
        let models: Vec<AudioCatalogModel> = profile
            .effective_models()
            .into_iter()
            .filter(|m| m.enabled)
            .filter_map(|m| {
                let caps: Vec<AudioCapabilityKind> = m
                    .capabilities
                    .iter()
                    .copied()
                    .filter_map(to_gen_cap)
                    .collect();
                if caps.is_empty() {
                    return None;
                }
                Some(AudioCatalogModel {
                    id: m.id,
                    label: m.label,
                    capabilities: caps,
                    voices: m.voices,
                    durations: m.durations,
                })
            })
            .collect();
        if !models.is_empty() {
            providers.push(AudioCatalogProvider {
                id: profile.id.clone(),
                name: profile.name.clone(),
                driver_label: profile.driver.label().to_owned(),
                models,
            });
        }
    }
    providers
}

fn safe_project_audio_path(root: &Path, rel: &Path) -> Option<PathBuf> {
    if !is_safe_audio_path(rel) {
        return None;
    }
    let canon_root = root.canonicalize().ok()?;
    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        cur.push(comp);
        let meta = cur.symlink_metadata().ok()?;
        if meta.is_symlink() {
            return None;
        }
    }
    if !cur.is_file() {
        return None;
    }
    let canon_file = cur.canonicalize().ok()?;
    canon_file.starts_with(&canon_root).then_some(canon_file)
}

fn request_json(req: &AudioRequest, include_confirm: bool) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("node_id".into(), json!(req.node_id));
    map.insert("prompt".into(), json!(req.prompt));
    map.insert("service".into(), json!(req.service));
    map.insert("model".into(), json!(req.model));
    map.insert("capability".into(), json!(req.capability.as_str()));
    map.insert("voice".into(), json!(req.voice));
    map.insert("seconds".into(), json!(req.seconds));
    map.insert("request_id".into(), json!(req.request_id));
    if include_confirm {
        map.insert("confirm".into(), json!(req.confirm));
    }
    Value::Object(map)
}

fn format_quote_amount(amount: f64) -> String {
    if amount.fract().abs() < 1e-9 {
        format!("{amount:.0}")
    } else {
        let s = format!("{amount:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

fn format_plan_limits(req: &AudioRequest, val: &Value) -> Option<String> {
    let mut notes = Vec::new();
    if let Some(limits) = val.get("limits").and_then(Value::as_object) {
        let seconds_allowed = limits
            .get("seconds_allowed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let durations: Vec<String> = limits
            .get("durations")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_u64)
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default();
        if seconds_allowed {
            if !durations.is_empty() {
                notes.push(format!("可选时长：{} 秒", durations.join("、")));
            } else if let (Some(min), Some(max)) = (
                limits.get("min_seconds").and_then(Value::as_u64),
                limits.get("max_seconds").and_then(Value::as_u64),
            ) {
                notes.push(format!("可选时长：{min}～{max} 秒"));
            }
        } else if req.capability.uses_duration() {
            notes.push("时长由服务自动决定".into());
        }
    }
    if val
        .get("sends_media")
        .and_then(Value::as_bool)
        .is_some_and(|sends| !sends)
    {
        notes.push("仅发送文本与参数，不附带素材文件".into());
    }
    (!notes.is_empty()).then(|| notes.join(" · "))
}

fn parse_plan_summary(req: &AudioRequest, val: Value) -> AudioPlanSummary {
    let service_label = val
        .get("service_name")
        .or_else(|| val.get("service"))
        .or_else(|| val.get("service_id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| req.service.clone())
        .unwrap_or_else(|| "默认服务".into());
    let model_label = val
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| req.model.clone())
        .unwrap_or_else(|| "默认模型".into());
    let cost_label = val
        .get("estimate")
        .and_then(|v| match v {
            Value::Null => None,
            Value::String(s) if !s.trim().is_empty() => Some(format!("预估费用：{}", s.trim())),
            Value::Number(n) => n
                .as_f64()
                .map(|amt| format!("预估费用：{}", format_quote_amount(amt))),
            Value::Object(o) => {
                if let (Some(amount), Some(unit)) = (
                    o.get("amount").and_then(Value::as_f64),
                    o.get("unit")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty()),
                ) {
                    let amt = format_quote_amount(amount);
                    let unit = unit.trim();
                    let detail = o
                        .get("detail")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    Some(match detail {
                        Some(d) => format!("预估费用：{amt} {unit}（{d}）"),
                        None => format!("预估费用：{amt} {unit}"),
                    })
                } else {
                    o.get("label")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| format!("预估费用：{}", s.trim()))
                }
            }
            _ => None,
        })
        .unwrap_or_else(|| "费用暂未提供报价，以服务实际计费为准".into());
    let limits_note = format_plan_limits(req, &val);
    let voices_note = val
        .get("voices")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .map(|arr| {
            let names: Vec<&str> = arr.iter().filter_map(Value::as_str).take(6).collect();
            if arr.len() > 6 {
                format!("可选音色：{} 等 {} 种", names.join("、"), arr.len())
            } else {
                format!("可选音色：{}", names.join("、"))
            }
        });
    AudioPlanSummary {
        service_label,
        model_label,
        limits_note,
        voices_note,
        cost_label,
        raw_preview: val.to_string(),
    }
}

impl HostFeedback for Studio {
    fn emit(&mut self, event: HostEvent) {
        if matches!(event, HostEvent::ClearHints) {
            self.shell.clear_hints();
        }
    }
}

impl AudioHost for Studio {
    fn audio_engine(&self) -> &AudioEngine {
        &self.audio.engine
    }

    fn audio_engine_mut(&mut self) -> &mut AudioEngine {
        &mut self.audio.engine
    }

    fn audio_draft(&self) -> Option<&AudioGenDraft> {
        self.audio.draft.as_ref()
    }

    fn audio_draft_mut(&mut self) -> Option<&mut AudioGenDraft> {
        self.audio.draft.as_mut()
    }

    fn close_audio_draft(&mut self) {
        self.audio.draft = None;
    }

    fn audio_catalog(&self) -> &[AudioCatalogProvider] {
        &self.audio.catalog
    }

    fn resolve_audio_path(&self, node_id: Id, asset_id: u64) -> Option<PathBuf> {
        let asset = self.session.board.project_node(node_id)?.audio.as_ref()?;
        if asset.id != asset_id {
            return None;
        }
        safe_project_audio_path(&self.session.root, &asset.file)
    }

    fn audio_waker(&self) -> Option<Waker> {
        self.waker.clone()
    }

    fn next_audio_request_id(&mut self, node_id: Id) -> String {
        self.audio.request_seq = self.audio.request_seq.wrapping_add(1);
        format!(
            "audio-{node_id}-{}-{}",
            paida_core::project::uid(),
            self.audio.request_seq
        )
    }

    fn stop_competing_media(&mut self) {
        if self.recut.is_some() {
            self.pause_recut_video();
        } else if self.deck.active().is_some() || self.player.is_some() {
            self.deck.stop();
            self.reconcile();
        }
    }

    fn plan_audio(&mut self, request: &AudioRequest) -> Result<AudioPlanSummary, String> {
        let payload = request_json(request, false);
        let op = Operation::parse("audio_plan", payload)?;
        let access = Access {
            write: true,
            allow_generation: true,
            ..Access::default()
        };
        let checked = Request::checked(access, op, None)?;
        let value = self.commit_command(checked)?;
        Ok(parse_plan_summary(request, value))
    }

    fn submit_audio(&mut self, request: &AudioRequest, revision: u64) -> Result<u64, String> {
        if !request.confirm {
            return Err("音频生成请求已取消".into());
        }
        let payload = request_json(request, true);
        let op = Operation::parse("audio_generate", payload)?;
        let task = self.enqueue(op, Some(revision))?;
        self.stop_competing_media();
        self.stop_audio_playback();
        Ok(task)
    }

    fn on_audio_action(&mut self, action: AudioAction) {
        match action {
            AudioAction::Select(id) => {
                self.session.selected = vec![id];
                self.sync_text();
            }
            AudioAction::OpenGeneration(id) => self.open_audio_generation(id),
            AudioAction::ImportInto(id) => {
                self.session.selected = vec![id];
                self.audio.import_pending = Some(id);
            }
            AudioAction::Export(id) => {
                self.audio.export_pending = Some(id);
            }
            AudioAction::CopyPath(id) => {
                self.audio.copy_pending = Some(id);
            }
            AudioAction::Reveal(id) => {
                self.audio.reveal_pending = Some(id);
            }
            AudioAction::OpenSettings => self.configure(),
            AudioAction::OpenReconcile(id) => {
                self.tasks_filter_node = Some(id);
                self.tasks_menu = true;
            }
            AudioAction::OpenNodeMenu(id, at) => {
                if self.shell.enabled {
                    self.open_node_popup(id, at);
                }
            }
            AudioAction::CancelGeneration(id) => self.stop_audio_generation(id),
        }
    }
}

impl Studio {
    pub(super) fn close_audio_draft(&mut self) {
        self.audio.draft = None;
    }

    pub(in crate::studio) fn stop_audio_playback(&mut self) {
        feat::stop_playback(self);
    }

    pub(in crate::studio) fn is_auditioning_audio(
        &self,
        node_id: Id,
        start_ms: Option<u32>,
        end_ms: Option<u32>,
        phone_filter: bool,
    ) -> bool {
        let Some(asset) = self
            .session
            .board
            .project_node(node_id)
            .and_then(|n| n.audio.as_ref())
        else {
            return false;
        };
        self.audio
            .engine
            .is_playing_range(node_id, asset.id, start_ms, end_ms, phone_filter)
    }

    pub(in crate::studio) fn toggle_audio_audition(
        &mut self,
        node_id: Id,
        start_ms: Option<u32>,
        end_ms: Option<u32>,
        phone_filter: bool,
    ) {
        let Some(asset) = self
            .session
            .board
            .project_node(node_id)
            .and_then(|n| n.audio.as_ref())
            .cloned()
        else {
            self.session.jobs.note("找不到可试听的音频素材");
            return;
        };
        if self.audio.engine.is_playing_range(
            node_id,
            asset.id,
            start_ms,
            end_ms,
            phone_filter,
        ) {
            feat::stop_playback(self);
            return;
        }
        if let Err(err) = feat::play_range(
            self,
            node_id,
            asset.id,
            asset.duration_ms,
            start_ms,
            end_ms,
            phone_filter,
        ) {
            self.session.jobs.note(err);
        }
    }

    pub(super) fn retain_valid_audio(&mut self) {
        let board = &self.session.board;
        let root = &self.session.root;
        if self
            .audio
            .draft
            .as_ref()
            .is_some_and(|d| board.get(d.node_id).is_none_or(|n| n.kind != Kind::Audio))
        {
            self.audio.draft = None;
        }
        self.audio.engine.retain_valid(|target| {
            let Some(asset) = board
                .project_node(target.node_id)
                .and_then(|n| n.audio.as_ref())
            else {
                return false;
            };
            asset.id == target.asset_id
                && safe_project_audio_path(root, &asset.file).as_deref() == Some(&target.path)
        });
    }

    pub(super) fn audio_blocking(&self) -> bool {
        self.audio.draft.is_some()
    }

    pub(super) fn audio_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if self.audio.draft.is_some() {
            return Some(feat::editor_key(self, e, tx));
        }
        None
    }

    /// Stop is always a separate action. If the old task just finished, a
    /// stale stop click must never create a new request.
    pub(super) fn stop_audio_generation(&mut self, id: Id) {
        if let Some(task_id) = self.session.jobs.generating_audio(id) {
            self.edit(Operation::Cancel(paida_service::operations::Task {
                task_id,
            }));
        }
    }

    fn audio_parameters(
        &self,
        id: Id,
        request_id: String,
        catalog: &[AudioCatalogProvider],
    ) -> Result<AudioGenDraft, String> {
        let node = self.session.node(id)?;
        if node.kind != Kind::Audio {
            return Err("请选择音频节点".into());
        }
        // Use exactly the service, voice and duration shown by both canvas
        // layouts. A catalog's first model is not necessarily the default.
        let selected = panel::composer::resolve_audio(self, node);
        let mut draft = AudioGenDraft::new(
            id,
            self.session.revision,
            &node.prompt,
            selected.cap,
            request_id,
            catalog,
        );
        if let Some(service) = selected.profile {
            draft.select_service(service.id.clone(), catalog);
        }
        if let Some(model) = selected.model {
            draft.select_model(model.id, catalog);
            if let Some(voice) = selected.voice {
                if model.voices.is_empty() {
                    draft.custom_voice = rune::TextEdit::new(voice);
                } else {
                    draft.voice = Some(voice);
                }
            }
            if selected.seconds.is_some() {
                draft.seconds = selected.seconds;
            }
        }
        Ok(draft)
    }

    /// Called only by an explicit Generate action. Leave the request id empty
    /// so the core also guards an outstanding task by its actual parameters.
    pub(super) fn generate_audio_now(&mut self, id: Id) {
        if self.audio_blocking()
            || self.gen_ui.visible()
            || self.project_transition_pending()
            || self.session.jobs.waiting(id)
        {
            return;
        }
        if self.draft.owner == Some(id) && self.draft.input.is_composing() {
            self.session.jobs.note("请先完成输入");
            return;
        }
        let edited = (self.draft.owner == Some(id)).then(|| self.draft.input.text.clone());
        self.sync_text();
        self.draft.close_popover();
        let result = (|| {
            let catalog = build_catalog(&self.session.services);
            let draft = self.audio_parameters(id, String::new(), &catalog)?;
            if edited
                .as_deref()
                .is_some_and(|text| text != draft.prompt.text)
            {
                return Err("音频内容已变化，请检查后再生成".to_owned());
            }
            if let Some(prefs) = self.draft.prefs_for(id)
                && (prefs
                    .service_id
                    .as_ref()
                    .is_some_and(|sid| Some(sid) != draft.service_id.as_ref())
                    || prefs
                        .model_id
                        .as_ref()
                        .is_some_and(|mid| Some(mid) != draft.model_id.as_ref()))
            {
                return Err("原音频模型已不可用，请重新选择音频模型".to_owned());
            }
            let request = draft.generation_request(&catalog)?;
            self.submit_audio(&request, draft.revision)
        })();
        if let Err(error) = result {
            self.session.jobs.note(error);
        }
    }

    /// Explicit parameter and audio-type controls still open the optional
    /// editor. Opening, closing and estimating never schedule generation.
    pub(super) fn open_audio_generation(&mut self, id: Id) {
        if self.session.jobs.waiting(id) {
            return;
        }
        self.sync_text();
        let catalog = build_catalog(&self.session.services);
        let request_id = self.next_audio_request_id(id);
        let Ok(draft) = self.audio_parameters(id, request_id, &catalog) else {
            return;
        };
        self.deck.stop();
        self.reconcile();
        self.draft.close_popover();
        self.audio.catalog = catalog;
        self.audio.draft = Some(draft);
    }

    pub(super) fn poll_audio(&mut self, _clock: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        if let Some(id) = self.audio.import_pending.take() {
            self.pick(Some(id), tx);
            changed = true;
        }
        if let Some(id) = self.audio.export_pending.take() {
            self.export_audio_file(id, tx);
            changed = true;
        }
        if let Some(id) = self.audio.reveal_pending.take() {
            self.reveal_audio_file(id, tx);
            changed = true;
        }
        if let Some(id) = self.audio.copy_pending.take() {
            self.copy_audio_relative_path(id, tx);
            changed = true;
        }
        if self.covered.is_some() {
            return changed;
        }
        let (audio_changed, playing) = feat::poll_audio(self);
        if playing {
            tx.wake_after(Duration::from_millis(33));
        }
        changed || audio_changed
    }

    pub(super) fn export_audio_file(&mut self, id: Id, tx: &mut Tx) {
        let Some(asset) = self.session.board.get(id).and_then(|n| n.audio.as_ref()) else {
            self.session.jobs.note("该节点没有可导出的 WAV 音频");
            return;
        };
        let Some(source) = safe_project_audio_path(&self.session.root, &asset.file) else {
            self.session.jobs.note("音频文件缺失或路径不安全，无法导出");
            return;
        };
        let options = FileDialogOptions {
            title: "导出 WAV 音频".into(),
            filters: vec![("WAV 音频".into(), vec!["wav".into()])],
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut Studio, result, _| {
            if let Ok(Some(mut path)) = result {
                if path.extension().is_none() {
                    path.set_extension("wav");
                }
                if source == path || path.exists() {
                    s.session.jobs.note("目标文件已存在，请选择新的文件名");
                    return;
                }
                match std::fs::copy(&source, &path) {
                    Ok(_) => s.session.jobs.note("已导出 WAV 音频"),
                    Err(e) => s.session.jobs.note(format!("导出未完成：{e}")),
                }
            }
        });
    }

    pub(super) fn reveal_audio_file(&mut self, id: Id, tx: &mut Tx) {
        let Some(asset) = self.session.board.get(id).and_then(|n| n.audio.as_ref()) else {
            self.session.jobs.note("该节点还没有 WAV 音频文件");
            return;
        };
        let Some(full) = safe_project_audio_path(&self.session.root, &asset.file) else {
            self.session.jobs.note("音频文件缺失或路径不安全，无法定位");
            return;
        };
        if let Err(err) = tx.reveal_path(&full) {
            self.session.jobs.note(format!("无法打开所在文件夹：{err}"));
        }
    }

    pub(super) fn copy_audio_relative_path(&mut self, id: Id, tx: &mut Tx) {
        let Some(asset) = self.session.board.get(id).and_then(|n| n.audio.as_ref()) else {
            return;
        };
        if !is_safe_audio_path(&asset.file) {
            return;
        }
        tx.copy(asset.file.to_string_lossy().into_owned());
        self.session.jobs.note("已复制项目内 WAV 相对路径");
    }

    pub(super) fn node_audio_view(&self, node: &Node) -> AudioNodeView {
        let id = node.id;
        let selected = self.session.selected.contains(&id);
        let asset = node.audio.as_ref().map(|a| AudioAssetView {
            id: a.id,
            duration_ms: a.duration_ms,
            peaks: a.peaks.clone(),
            sample_rate: a.sample_rate,
            channels: a.channels,
            capability: a.capability.map(panel::composer::to_feat_audio_cap),
            file_label: a
                .file
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        });
        let rec_count = self.session.jobs.recoverable_for(id).len();
        let status = if rec_count > 0 {
            AudioStatus::NeedsReconcile { count: rec_count }
        } else if self.session.jobs.waiting(id) {
            let pending_n = self.session.jobs.pending_count(id);
            if let Some(task) = self.session.jobs.generating_audio(id) {
                let pct = self.session.jobs.receipt(task).and_then(|r| r.percent);
                AudioStatus::Generating {
                    count: pending_n.max(1),
                    percent: pct,
                }
            } else {
                AudioStatus::Importing
            }
        } else if let Some(a) = &node.audio {
            if safe_project_audio_path(&self.session.root, &a.file).is_none() {
                AudioStatus::Error("音频文件缺失".into())
            } else {
                AudioStatus::Ready
            }
        } else {
            AudioStatus::Empty
        };
        AudioNodeView {
            id,
            title: node.title.clone(),
            prompt: node.prompt.clone(),
            selected,
            asset,
            status,
        }
    }
}

pub(super) fn card(s: &Studio, node: &Node, x: f32, y: f32, nw: f32, nh: f32) -> El {
    let id = node.id;
    let view = s.node_audio_view(node);
    feat::card_view(
        s,
        &view,
        nw,
        nh,
        move |studio: &mut Studio, d, tx| studio.drag_node(id, d, tx),
        move |studio: &mut Studio, p, tx| {
            if studio.shell.enabled {
                studio.open_node_popup(id, [x + p[0], y + p[1]]);
                tx.instant();
            }
        },
    )
}

pub(super) fn overlay(s: &Studio, w: f32, h: f32, root: El) -> El {
    if let Some(dialog) = feat::editor_view(s, w, h) {
        root.child(dialog)
    } else {
        root
    }
}

#[cfg(test)]
mod tests;
