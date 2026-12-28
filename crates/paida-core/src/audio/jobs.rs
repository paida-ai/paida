//! Headless independent audio generation planning, idempotency, worker
//! execution, WAV normalization, and drift-checked publishing.
use super::{
    AudioAsset, AudioCapability, AudioOrigin, MAX_AUDIO_DURATION_MS, MAX_AUDIO_GENERATED_BYTES,
    NORMALIZED_SAMPLE_RATE, cleanup_audio_asset, normalize_audio_bytes,
};
use crate::{
    Session,
    canvas::{Id, Kind},
    generation::{
        self, AudioRequest, Driver, ErrorKind, ModelEntry, Profile, provider_parameters,
        provider_quote, sha256_hex, validate_audio_request,
    },
    jobs::{
        Destination, JournalEntry, ResultMedia, TaskJournal, TaskScope, project_key,
        task_journal_path,
    },
    project::uid,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const MAX_AUDIO_PROMPT_BYTES: usize = 8192;
const MAX_AUDIO_LINK_REFS: usize = 32;
const MAX_REQUEST_ID_BYTES: usize = 256;

/// Flat request options for independent audio planning and generation.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct AudioOptions {
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    pub capability: AudioCapability,
    #[serde(default)]
    pub voice: Option<String>,
    #[serde(default)]
    pub seconds: Option<u32>,
    #[serde(default)]
    pub request_id: Option<String>,
}

/// Immutable target/origin snapshot verified before publishing a worker result.
#[derive(Clone, Debug)]
pub(crate) struct AudioBinding {
    pub node_id: Id,
    pub service_id: String,
    pub model_id: String,
    pub capability: AudioCapability,
    pub prompt: String,
    pub references: Vec<Id>,
    pub prior_audio_id: Option<u64>,
    pub previous_prompt: String,
    pub idem_key: String,
}

/// Outcome returned by an audio generation worker while preserving ambiguity.
pub(crate) enum AudioOutcome {
    Ready {
        asset: AudioAsset,
        expected: Box<AudioBinding>,
    },
    Failed {
        message: String,
        ambiguous: bool,
    },
}

struct PreparedAudio {
    profile: Profile,
    model: ModelEntry,
    capability: AudioCapability,
    prompt: String,
    voice: Option<String>,
    seconds: Option<u32>,
    request_id: Option<String>,
    idem_key: String,
    params_hash: String,
    references: Vec<Id>,
    prior_audio_id: Option<u64>,
    previous_prompt: String,
    parameters: Value,
}

fn validate_request_id(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(id) = raw else {
        return Ok(None);
    };
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed != id
        || id.len() > MAX_REQUEST_ID_BYTES
        || id.chars().any(char::is_control)
    {
        return Err("幂等标识格式无效".into());
    }
    Ok(Some(id.to_owned()))
}

fn push_field(buf: &mut Vec<u8>, value: &str) {
    buf.extend_from_slice(&(value.len() as u64).to_be_bytes());
    buf.extend_from_slice(value.as_bytes());
}

fn compute_params_hash(
    node_id: Id,
    service_id: &str,
    model_id: &str,
    capability: AudioCapability,
    prompt: &str,
    voice: Option<&str>,
    seconds: Option<u32>,
) -> String {
    let mut buf = Vec::new();
    push_field(&mut buf, "paida-audio-params-v1");
    buf.extend_from_slice(&node_id.to_be_bytes());
    push_field(&mut buf, service_id);
    push_field(&mut buf, model_id);
    push_field(&mut buf, capability.as_str());
    push_field(&mut buf, prompt);
    push_field(&mut buf, voice.unwrap_or(""));
    buf.extend_from_slice(&seconds.unwrap_or(0).to_be_bytes());
    sha256_hex(&buf)
}

fn compute_request_key(request_id: &str) -> String {
    let mut buf = Vec::new();
    push_field(&mut buf, "paida-audio-rid-v1");
    push_field(&mut buf, request_id);
    sha256_hex(&buf)
}

/// Sniffs a supported audio container extension from leading header bytes.
pub(crate) fn sniff_audio_extension(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Ok("wav");
    }
    if bytes.starts_with(b"fLaC") {
        return Ok("flac");
    }
    if bytes.starts_with(b"OggS") {
        return Ok("ogg");
    }
    if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
        return Ok("m4a");
    }
    if bytes.starts_with(b"ADIF")
        || (bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xF6) == 0xF0)
    {
        return Ok("aac");
    }
    if bytes.starts_with(b"ID3")
        || (bytes.len() >= 2
            && bytes[0] == 0xFF
            && (bytes[1] & 0xE0) == 0xE0
            && (bytes[1] & 0x06) != 0)
    {
        return Ok("mp3");
    }
    Err("服务返回的音频格式无效或不受支持".into())
}

/// Normalizes worker-fetched audio bytes into a portable `.wav` and binds safe metadata.
pub(crate) fn finalize_audio_bytes(
    root: &Path,
    bytes: &[u8],
    asset_id: u64,
    capability: AudioCapability,
    prompt: String,
    generation: AudioOrigin,
    stop: &AtomicBool,
) -> Result<AudioAsset, String> {
    let ext = sniff_audio_extension(bytes)?;
    let mut asset = normalize_audio_bytes(root, ext, bytes, asset_id, stop)?;
    asset.capability = Some(capability);
    asset.prompt = Some(prompt);
    asset.generation = Some(generation);
    if !asset.valid() {
        cleanup_audio_asset(root, &asset);
        return Err("音频资产元数据无效".into());
    }
    Ok(asset)
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn duration_list(value: Option<&Value>) -> Vec<u32> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_u64)
                .filter_map(|v| u32::try_from(v).ok())
                .filter(|&v| (1..=600).contains(&v))
                .collect()
        })
        .unwrap_or_default()
}

fn resolved_voices(model: &ModelEntry, params: &Value) -> Vec<String> {
    let hook_voices = string_list(params.get("voices"));
    if !model.voices.is_empty() && !hook_voices.is_empty() {
        model
            .voices
            .iter()
            .filter(|v| hook_voices.contains(v))
            .cloned()
            .collect()
    } else if !hook_voices.is_empty() {
        hook_voices
    } else {
        model.voices.clone()
    }
}

fn quote_selection(
    model_id: &str,
    capability: AudioCapability,
    voice: Option<&str>,
    seconds: Option<u32>,
) -> Value {
    let mut map = Map::new();
    map.insert("model".into(), json!(model_id));
    map.insert("capability".into(), json!(capability.to_generation()));
    if let Some(v) = voice {
        map.insert("voice".into(), json!(v));
    }
    if let Some(s) = seconds {
        map.insert("seconds".into(), json!(s));
    }
    Value::Object(map)
}

fn check_idempotency(
    session: &Session,
    node_id: Id,
    prepared: &PreparedAudio,
) -> Result<(), String> {
    if prepared.request_id.is_some() {
        if let Some((task_id, existing_hash)) = session.jobs.audio_keys.get(&prepared.idem_key) {
            if existing_hash != &prepared.params_hash {
                return Err("请求编号已被不同参数的任务占用，未重复提交".into());
            }
            return Err(format!("相同请求已提交（任务 {task_id}），未重复提交"));
        }
        if let Some((task_id, _)) = session
            .jobs
            .active_keys
            .iter()
            .find(|(_, (_, key))| key == &prepared.idem_key)
        {
            return Err(format!("相同请求正在执行（任务 {task_id}），未重复提交"));
        }
        if session.should_persist_journal()
            && let Ok(path) = task_journal_path()
        {
            let journal = TaskJournal::load(&path);
            if let Some(entry) = journal
                .entries
                .iter()
                .find(|e| e.idempotency_key.as_deref() == Some(prepared.idem_key.as_str()))
            {
                let same_binding = entry.node_id == Some(node_id)
                    && entry.service_id == prepared.profile.id
                    && entry.model_id.as_deref() == Some(prepared.model.id.as_str())
                    && entry.capability == Some(prepared.capability.to_generation())
                    && entry.prompt == prepared.prompt;
                if !same_binding {
                    return Err("请求编号已被不同参数的任务占用，未重复提交".into());
                }
                return Err(format!(
                    "相同请求已存在（任务 {}，状态 {}），未重复提交",
                    entry.task_id, entry.status
                ));
            }
        }
        return Ok(());
    }

    if session
        .jobs
        .active_keys
        .values()
        .any(|(_, key)| key == &prepared.idem_key)
    {
        return Err("相同参数的音频任务正在执行，未重复提交".into());
    }
    if session
        .jobs
        .audio_ambiguous_keys
        .contains(&prepared.idem_key)
    {
        return Err("相同参数的音频请求状态待核对，已阻止重复提交".into());
    }
    if session.should_persist_journal()
        && let Ok(path) = task_journal_path()
    {
        let key = project_key(&session.root);
        let journal = TaskJournal::load(&path);
        if let Some(entry) = journal.for_project(&key).into_iter().find(|e| {
            e.idempotency_key.as_deref() == Some(prepared.idem_key.as_str()) && e.is_pending()
        }) {
            return Err(format!(
                "相同参数的音频请求正在处理或待核对（任务 {}），已阻止重复提交",
                entry.task_id
            ));
        }
    }
    Ok(())
}

impl Session {
    fn prepare_audio(
        &self,
        node_id: Id,
        prompt: &str,
        options: &AudioOptions,
    ) -> Result<PreparedAudio, String> {
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        let node = self.node(node_id)?;
        if node.kind != Kind::Audio {
            return Err("请选择音频节点".into());
        }
        let references = self.board.inputs(node_id);
        if references.len() > MAX_AUDIO_LINK_REFS {
            return Err("单次最多关联 32 个参考节点".into());
        }
        let request_id = validate_request_id(options.request_id.as_deref())?;
        let gen_cap = options.capability.to_generation();
        let (profile, model) = self.services.resolve_model(
            gen_cap,
            options.service.as_deref(),
            options.model.as_deref(),
        )?;
        let params_hash = compute_params_hash(
            node_id,
            &profile.id,
            &model.id,
            options.capability,
            prompt,
            options.voice.as_deref(),
            options.seconds,
        );
        let idem_key = request_id
            .as_deref()
            .map(compute_request_key)
            .unwrap_or_else(|| params_hash.clone());
        let request = AudioRequest {
            capability: gen_cap,
            model: Some(model.id.clone()),
            prompt: prompt.to_owned(),
            voice: options.voice.clone(),
            seconds: options.seconds,
            idempotency_key: Some(idem_key.clone()),
        };
        validate_audio_request(profile, &request)?;
        let stop = AtomicBool::new(false);
        let parameters = provider_parameters(
            profile,
            &json!({ "model": model.id, "capability": gen_cap }),
            &stop,
        )?;
        Ok(PreparedAudio {
            profile: profile.clone(),
            model,
            capability: options.capability,
            prompt: prompt.to_owned(),
            voice: options.voice.clone(),
            seconds: options.seconds,
            request_id,
            idem_key,
            params_hash,
            references,
            prior_audio_id: node.audio.as_ref().map(|a| a.id),
            previous_prompt: node.prompt.clone(),
            parameters,
        })
    }

    /// Validates an independent audio generation request without network access.
    /// Returns allowed model, parameter limits, voices, and any local JS estimate
    /// using metadata only (no prompt text or sample media is passed to pricing scripts).
    pub fn audio_plan(
        &self,
        node_id: Id,
        prompt: &str,
        options: &AudioOptions,
    ) -> Result<Value, String> {
        let prepared = self.prepare_audio(node_id, prompt, options)?;
        let stop = AtomicBool::new(false);
        let selection = quote_selection(
            &prepared.model.id,
            prepared.capability,
            prepared.voice.as_deref(),
            prepared.seconds,
        );
        let estimate = provider_quote(&prepared.profile, &selection, &stop)?;
        let voices = resolved_voices(&prepared.model, &prepared.parameters);
        let durations = duration_list(prepared.parameters.get("durations"));
        let seconds_allowed = match prepared.profile.driver {
            Driver::Plugin => {
                !durations.is_empty() || prepared.capability != AudioCapability::Speech
            }
            _ => false,
        };
        let voice_allowed =
            prepared.capability == AudioCapability::Speech || !prepared.model.voices.is_empty();
        Ok(json!({
            "node_id": node_id,
            "service_id": prepared.profile.id,
            "service_name": prepared.profile.name,
            "driver": prepared.profile.driver,
            "model": prepared.model.id,
            "capability": prepared.capability,
            "voice": prepared.voice,
            "seconds": prepared.seconds,
            "request_id": prepared.request_id,
            "reference_ids": prepared.references,
            "sends_media": false,
            "prompt_bytes": prepared.prompt.len(),
            "limits": {
                "max_prompt_bytes": MAX_AUDIO_PROMPT_BYTES,
                "min_seconds": 1,
                "max_seconds": 600,
                "seconds_allowed": seconds_allowed,
                "durations": durations,
                "voice_allowed": voice_allowed,
                "max_output_bytes": MAX_AUDIO_GENERATED_BYTES,
                "max_output_duration_ms": MAX_AUDIO_DURATION_MS,
                "normalized_sample_rate": NORMALIZED_SAMPLE_RATE,
            },
            "voices": voices,
            "parameters": prepared.parameters,
            "estimate": estimate,
            "confirmation_required": false,
            "charge": "仅发送所选文本提示词与参数，不发送参考文件。由外部服务计费，拍嗒不自动重试。",
        }))
    }

    /// Starts one background audio job unless the caller explicitly declines.
    /// Sends only the selected textual prompt and validated parameters; never sends
    /// linked media or private files, and never overwrites previously adopted audio.
    pub fn start_audio(
        &mut self,
        node_id: Id,
        prompt: &str,
        options: AudioOptions,
        confirm: bool,
    ) -> Result<Id, String> {
        if !confirm {
            return Err("未生成音频，调用方设置了 confirm=false".into());
        }
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        self.jobs.admission(node_id)?;
        let prepared = self.prepare_audio(node_id, prompt, &options)?;
        check_idempotency(self, node_id, &prepared)?;

        let task = uid();
        let gen_cap = prepared.capability.to_generation();
        let kind_label = prepared.capability.as_str();
        let service_id = prepared.profile.id.clone();
        let model_id = prepared.model.id.clone();
        let idem_key = prepared.idem_key.clone();
        let params_hash = prepared.params_hash.clone();
        let has_request_id = prepared.request_id.is_some();
        let previous_prompt = prepared.previous_prompt.clone();
        let prompt_owned = prepared.prompt.clone();
        let profile = prepared.profile;
        let expected = AudioBinding {
            node_id,
            service_id: service_id.clone(),
            model_id: model_id.clone(),
            capability: prepared.capability,
            prompt: prompt_owned.clone(),
            references: prepared.references,
            prior_audio_id: prepared.prior_audio_id,
            previous_prompt: previous_prompt.clone(),
            idem_key: idem_key.clone(),
        };
        let request = AudioRequest {
            capability: gen_cap,
            model: Some(model_id.clone()),
            prompt: prompt_owned.clone(),
            voice: prepared.voice,
            seconds: prepared.seconds,
            idempotency_key: Some(idem_key.clone()),
        };
        let root = self.root.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let progress = self.jobs.milestones_sender();
        let wake = self.wake.clone();
        let stop_flag = stop.clone();

        self.jobs.note(format!("已送往 {}", profile.name));
        self.jobs.start(
            task,
            stop,
            Destination::AudioGenerate(node_id),
            wake.clone(),
            move || {
                let update = |item| {
                    let _ = progress.send((task, item));
                    if let Some(w) = &wake {
                        w();
                    }
                };
                let bytes = match generation::generate_audio(&profile, request, &stop_flag, &update)
                {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        return Ok(ResultMedia::AudioOutcome(Box::new(AudioOutcome::Failed {
                            message: err.message,
                            ambiguous: err.kind == ErrorKind::Unknown,
                        })));
                    }
                };
                if stop_flag.load(Ordering::Acquire) {
                    return Ok(ResultMedia::AudioOutcome(Box::new(AudioOutcome::Failed {
                        message: "已停止接收，外部音频请求可能已计费，请核对，勿重复提交".into(),
                        ambiguous: true,
                    })));
                }
                let origin = AudioOrigin {
                    service_id: expected.service_id.clone(),
                    model: Some(expected.model_id.clone()),
                    capability: expected.capability,
                    references: expected.references.clone(),
                    seed: None,
                };
                let asset = match finalize_audio_bytes(
                    &root,
                    &bytes,
                    uid(),
                    expected.capability,
                    expected.prompt.clone(),
                    origin,
                    &stop_flag,
                ) {
                    Ok(asset) => asset,
                    Err(message) => {
                        return Ok(ResultMedia::AudioOutcome(Box::new(AudioOutcome::Failed {
                            message,
                            ambiguous: true,
                        })));
                    }
                };
                if stop_flag.load(Ordering::Acquire) {
                    cleanup_audio_asset(&root, &asset);
                    return Ok(ResultMedia::AudioOutcome(Box::new(AudioOutcome::Failed {
                        message: "已停止接收，外部音频请求可能已计费，请核对，勿重复提交".into(),
                        ambiguous: true,
                    })));
                }
                Ok(ResultMedia::AudioOutcome(Box::new(AudioOutcome::Ready {
                    asset,
                    expected: Box::new(expected),
                })))
            },
        );
        self.jobs
            .active_keys
            .insert(task, (node_id, idem_key.clone()));
        if has_request_id {
            self.jobs
                .audio_keys
                .insert(idem_key.clone(), (task, params_hash));
        }
        let now = crate::jobs::journal_now_epoch_s();
        if let Some(r) = self.jobs.receipts.back_mut() {
            r.service_id = Some(service_id.clone());
            r.model_id = Some(model_id.clone());
            r.kind = Some(kind_label);
            r.created_epoch_s = now;
            r.updated_epoch_s = now;
        }
        if self.should_persist_journal() {
            let pkey = project_key(&self.root);
            crate::jobs::journal_upsert(JournalEntry {
                task_id: task,
                project_key: Some(pkey),
                scope: TaskScope::CanvasNode,
                node_id: Some(node_id),
                kind: Some(kind_label.into()),
                capability: Some(gen_cap),
                service_id,
                model_id: Some(model_id),
                external_id: None,
                account_hash: None,
                idempotency_key: Some(idem_key),
                prompt: prompt_owned,
                seed: None,
                originals: vec![],
                workflow: None,
                continuity: None,
                text_sources: Vec::new(),
                prior: None,
                previous_prompt,
                status: "running".into(),
                result_node_id: None,
                result_take_id: None,
                message: String::new(),
                created_epoch_s: now,
                updated_epoch_s: now,
            });
        }
        Ok(task)
    }

    /// Publishes a worker-normalized audio asset only if the target node still matches
    /// the immutable binding captured before submission.
    pub(crate) fn attach_generated_audio(
        &mut self,
        asset: AudioAsset,
        expected: AudioBinding,
    ) -> Result<(Id, Option<Id>, &'static str), String> {
        let Some(current) = self.board.get(expected.node_id) else {
            cleanup_audio_asset(&self.root, &asset);
            return Err("原节点已删除，未应用音频结果".into());
        };
        if current.kind != Kind::Audio {
            cleanup_audio_asset(&self.root, &asset);
            return Err("原节点类型已变更，未应用音频结果".into());
        }
        if current.audio.as_ref().map(|a| a.id) != expected.prior_audio_id {
            cleanup_audio_asset(&self.root, &asset);
            return Err("原节点音频已变更，未覆盖画布".into());
        }
        if current.prompt != expected.previous_prompt {
            cleanup_audio_asset(&self.root, &asset);
            return Err("原节点内容已变更，未应用音频结果".into());
        }
        let origin_matches = asset.capability == Some(expected.capability)
            && asset.generation.as_ref().is_some_and(|g| {
                g.service_id == expected.service_id
                    && g.model.as_deref() == Some(expected.model_id.as_str())
                    && g.capability == expected.capability
            });
        if !origin_matches {
            cleanup_audio_asset(&self.root, &asset);
            return Err("音频结果来源与请求绑定不一致，已拒绝写入".into());
        }
        match self.publish_audio_asset(
            Some(expected.node_id),
            asset.clone(),
            &expected.references,
            false,
        ) {
            Ok(res) => Ok((
                res.node_id,
                Some(res.asset_id),
                if res.created_node {
                    "已创建独立音频节点，保留原音频"
                } else {
                    "音频已生成"
                },
            )),
            Err(err) => {
                cleanup_audio_asset(&self.root, &asset);
                Err(err)
            }
        }
    }
}
