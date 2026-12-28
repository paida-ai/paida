mod errors;
mod probe;
mod receipt;
mod wire;

pub use errors::{
    ERROR_BODY_LIMIT, ErrorKind, GenError, classify_network_error, endpoint_hint,
    is_rejected_status, parse_retry_after, probe_hint, redact_error_body,
};
pub use probe::{CatalogModel, CatalogProbe, probe, probe_catalog};
pub use receipt::{
    Receipt, ReceiptStatus, ReceiptStore, account_hash, idempotency_key,
    idempotency_key_with_extras, now_epoch_s, receipts_path, sha256_hex,
};
pub(crate) use wire::{AUDIO_LIMIT, MediaKind, Reply, Wire, json_echoes_secret};

use crate::{
    AudioControl, Capability, Driver, Input, Observer, PerformanceMode, Profile, RequestExtras,
    Result, check_stop, plugin::PluginMediaRequest,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::time::{sleep, timeout};

pub(crate) fn event_loop() -> std::result::Result<tokio::runtime::Runtime, GenError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| GenError::rejected("runtime_init", "无法启动服务请求线程"))
}

pub(crate) fn ensure_no_pending_duplicate(
    wire: &Wire<'_>,
    model_id: &str,
    idem: &str,
) -> std::result::Result<(), GenError> {
    if idem.is_empty() {
        return Ok(());
    }
    let Some(path) = wire.receipt_path() else {
        return Ok(());
    };
    // A damaged snapshot cannot establish that a paid request is safe to send.
    let store = ReceiptStore::read_checked(path).map_err(|_| {
        GenError::rejected(
            "receipt_store_unavailable",
            "无法核对本机任务回执，未发起生成",
        )
    })?;
    for rec in store.pending() {
        if rec.service_id == wire.p.id && rec.idempotency_key == idem {
            if rec.driver == wire.p.driver
                && rec.model == model_id
                && rec.account_hash == wire.account
            {
                return Err(GenError::unknown(
                    "duplicate_pending_task",
                    "已有相同请求正在处理或待核对，已阻止重复提交，请使用恢复查询",
                ));
            }
            return Err(GenError::unknown(
                "task_binding_mismatch",
                "存在同标识但服务、模型、凭据或插件摘要已变更的待核对任务，已阻止重复提交",
            ));
        }
    }
    Ok(())
}

/// Backward-compatible wrapper returning a plain message string.
pub fn generate(
    profile: &Profile,
    input: Input,
    stop: &AtomicBool,
    observer: &Observer<'_>,
) -> Result<Vec<u8>> {
    generate_with(profile, input, None, stop, observer).map_err(|e| e.message)
}

/// Full Phase-09 entrypoint returning structured `GenError` (`Rejected` vs `Unknown`).
pub fn generate_with(
    profile: &Profile,
    input: Input,
    extras: Option<&RequestExtras>,
    stop: &AtomicBool,
    observer: &Observer<'_>,
) -> std::result::Result<Vec<u8>, GenError> {
    generate_with_local_receipt(profile, input, extras, stop, observer, None)
}

/// Notify the local project owner immediately before committing an accepted
/// receipt. This hook is never an HTTP, model or provider-plugin parameter.
pub fn generate_with_local_receipt(
    profile: &Profile,
    input: Input,
    extras: Option<&RequestExtras>,
    stop: &AtomicBool,
    observer: &Observer<'_>,
    before_receipt: Option<&(dyn Fn(&Receipt) + Send + Sync)>,
) -> std::result::Result<Vec<u8>, GenError> {
    check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
    super::validate_profile(profile).map_err(|m| GenError::rejected("invalid_profile", m))?;
    super::validate_inputs_with(
        profile,
        input.capability,
        &input.prompt,
        input.images.len(),
        input.dimensions,
        input.seconds,
        extras,
    )
    .map_err(|message| {
        // The runtime parameter hook now runs during preflight. Preserve
        // the distinct error for a broken plugin without inspecting it a
        // second time on a successful check.
        if profile.driver == Driver::Plugin
            && let Err(issue) = super::plugin::verify_plugin(profile)
        {
            return GenError::rejected("invalid_plugin", issue);
        }
        GenError::rejected("preflight_failed", message)
    })?;
    if !input.capability.picture() {
        return Err(GenError::rejected(
            "unsupported_capability",
            "文本对话与独立音频不能进入图片或视频生成流程",
        ));
    }
    if input.capability.mask() != input.mask.is_some() {
        return Err(GenError::rejected("invalid_mask", "蒙版与操作类型不符"));
    }
    if input.images.iter().map(Vec::len).sum::<usize>()
        + input.mask.as_ref().map_or(0, Vec::len)
        + extras.map_or(0, |e| {
            e.videos
                .iter()
                .chain(&e.audios)
                .map(Vec::len)
                .sum::<usize>()
        })
        + extras
            .and_then(|e| e.first_frame.as_ref())
            .map_or(0, Vec::len)
        + extras
            .and_then(|e| e.last_frame.as_ref())
            .map_or(0, Vec::len)
        > 96 * 1024 * 1024
    {
        return Err(GenError::rejected(
            "input_limit",
            "参考素材总大小超过 96 MiB",
        ));
    }
    let selected = profile
        .select_model(
            input.capability,
            extras.and_then(|e| e.model_override.as_deref()),
        )
        .map_err(|m| GenError::rejected("preflight_failed", m))?;
    let default_extras = RequestExtras::default();
    let opts = extras.unwrap_or(&default_extras);
    let plan = if profile.workflows.is_empty() && selected.tela.is_none() {
        None
    } else {
        super::resolve_plan(
            profile,
            input.capability,
            input.images.len(),
            input.dimensions,
            input.seconds,
            opts,
        )
        .map_err(|m| GenError::rejected("preflight_failed", m))?
    };
    if let Some(ref plan) = plan {
        plan.resolve_seed(input.seed)
            .map_err(|m| GenError::rejected("preflight_failed", m))?;
    }
    let model_id = if !profile.models.is_empty()
        || extras.and_then(|e| e.model_override.as_deref()).is_some()
    {
        selected.id.as_str()
    } else {
        profile.model.as_str()
    };
    let idem = extras
        .and_then(|e| e.idempotency_key.clone())
        .unwrap_or_else(|| {
            let mut key_images = input.images.clone();
            if input.capability == Capability::FirstLastFrame
                && let Some(last) = extras.and_then(|e| e.last_frame.as_ref())
            {
                key_images.push(last.clone());
            }
            // Two selections on the same photo can share the prompt and a
            // model-locked seed. They are distinct masked workflow requests.
            if plan.is_some()
                && let Some(mask) = &input.mask
            {
                key_images.push(sha256_hex(mask).into_bytes());
            }
            let base = idempotency_key_with_extras(
                &profile.id,
                model_id,
                input.capability,
                &input.prompt,
                input.dimensions.or(profile.size),
                input.seconds.or(profile.seconds),
                input.seed,
                &key_images,
                extras.and_then(|e| e.aspect_ratio.as_deref()),
                extras.and_then(|e| e.resolution.as_deref()),
                extras.and_then(|e| e.generate_audio),
            );
            super::workflow_idempotency_key_v3(
                &base,
                plan.as_ref(),
                &opts.videos,
                &opts.audios,
                opts.first_frame.as_deref(),
                opts.last_frame.as_deref(),
                opts.negative_prompt.as_deref(),
                opts.anchor_strength,
                opts.motion_guidance,
                &opts.image_roles,
                opts.performance_mode,
                opts.lip_sync_window,
            )
        });
    let plugin_generate_audio = if profile.driver == Driver::Plugin {
        match (opts.performance_mode, opts.generate_audio) {
            (Some(PerformanceMode::SilentListen), None)
                if selected.audio_control == AudioControl::Toggle
                    && super::media_limits::fetch_dynamic_limits(
                        profile,
                        model_id,
                        input.capability,
                    )
                    .supports_audio_toggle
                        != Some(false) =>
            {
                Some(false)
            }
            (_, explicit) => explicit,
        }
    } else {
        opts.generate_audio
    };
    let receipt_file = receipts_path().ok();
    event_loop()?.block_on(async {
        let mut wire = Wire::new(
            profile,
            input.capability.video(),
            observer,
            None,
            extras,
            idem.clone(),
            receipt_file,
            Some(model_id),
        )?;
        wire.before_receipt = before_receipt;
        ensure_no_pending_duplicate(&wire, model_id, &idem)?;
        check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
        wire.note("提交到生成服务", None);
        let run = async {
            match profile.driver {
                Driver::Comfyui => super::comfy::execute(&wire, &input, plan.as_ref()).await,
                Driver::Custom => super::custom::execute(&wire, &input).await,
                Driver::Openai | Driver::Tela => {
                    super::compatible::execute(&wire, &input, plan.as_ref()).await
                }
                Driver::Plugin => {
                    let mut scoped_images = input.images.clone();
                    if input.capability == Capability::FirstLastFrame
                        && let Some(last) = extras.and_then(|e| e.last_frame.as_ref())
                    {
                        scoped_images.push(last.clone());
                    }
                    let req = PluginMediaRequest {
                        capability: input.capability,
                        model: model_id,
                        prompt: &input.prompt,
                        negative_prompt: extras
                            .and_then(|e| e.negative_prompt.as_deref())
                            .map(str::trim)
                            .filter(|s| !s.is_empty()),
                        aspect_ratio: extras.and_then(|e| e.aspect_ratio.as_deref()),
                        resolution: extras.and_then(|e| e.resolution.as_deref()),
                        seconds: input.seconds.or(profile.seconds),
                        voice: None,
                        generate_audio: plugin_generate_audio,
                        performance_mode: extras.and_then(|e| e.performance_mode),
                        lip_sync_window: extras.and_then(|e| e.lip_sync_window),
                        images: &scoped_images,
                        mask: input.mask.as_deref(),
                        media_kind: if input.capability.video() {
                            MediaKind::Video
                        } else {
                            MediaKind::Image
                        },
                    };
                    super::plugin::execute_media(&wire, req, stop).await
                }
            }
        };
        let cancelled = async {
            while !stop.load(Ordering::Acquire) {
                sleep(Duration::from_millis(70)).await
            }
        };
        let result = match tokio::select! {
            biased;
            _ = cancelled => {
                wire.cancel().await;
                return Err(GenError::unknown(
                    "cancelled_after_submit",
                    "停止等待，外部任务是否已取消请在对应服务核对",
                ));
            }
            value = timeout(Duration::from_secs(profile.timeout_seconds), run) => {
                value.map_err(|_| {
                    GenError::unknown(
                        "timeout",
                        "生成请求超时，请核对外部任务，避免重复计费",
                    )
                })?
            }
        } {
            Ok(bytes) => bytes,
            Err(err) => {
                if stop.load(Ordering::Acquire) {
                    wire.cancel().await;
                }
                return Err(err);
            }
        };
        check_stop(stop).map_err(|m| GenError::unknown("cancelled_after_submit", m))?;
        wire.note(
            if input.capability == Capability::Panorama {
                "合成全景"
            } else {
                "核对生成结果"
            },
            (profile.driver != Driver::Comfyui).then_some(98),
        );
        Ok(result)
    })
}

/// Single read-only recovery GET for an existing persisted receipt.
/// Never sends a POST request and validates service, driver, model, enabled state,
/// and `account_hash` (which pins the plugin SHA-256 digest for `Driver::Plugin`).
pub fn recover_receipt(
    profile: &Profile,
    receipt: &Receipt,
    stop: &AtomicBool,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    recover_receipt_inner(profile, receipt, None, None, stop)
}

/// Reconcile with the original journal capability so a ComfyUI preview image
/// cannot be mistaken for the requested video (or vice versa).
pub fn recover_receipt_for_capability(
    profile: &Profile,
    receipt: &Receipt,
    capability: Capability,
    stop: &AtomicBool,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    recover_receipt_inner(profile, receipt, Some(capability), None, stop)
}

/// GET-only recovery for an approved, versioned workflow. A retired version
/// may finish its pending tasks, but cannot submit another one. Never switch
/// a historical job to the current preset or to a legacy graph.
pub fn recover_receipt_for_workflow(
    profile: &Profile,
    receipt: &Receipt,
    capability: Capability,
    workflow: &crate::WorkflowPlan,
    stop: &AtomicBool,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    recover_receipt_inner(profile, receipt, Some(capability), Some(workflow), stop)
}

fn recover_receipt_inner(
    profile: &Profile,
    receipt: &Receipt,
    capability: Option<Capability>,
    workflow: Option<&crate::WorkflowPlan>,
    stop: &AtomicBool,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
    super::validate_profile(profile).map_err(|m| GenError::rejected("invalid_profile", m))?;
    if profile.id != receipt.service_id {
        return Err(GenError::rejected(
            "service_mismatch",
            "服务编号与任务记录不符，跳过恢复查询",
        ));
    }
    if profile.driver != receipt.driver {
        return Err(GenError::rejected(
            "driver_mismatch",
            "服务驱动与任务记录不符，跳过恢复查询",
        ));
    }
    if !profile.enabled {
        return Err(GenError::rejected(
            "service_disabled",
            "服务已停用，跳过恢复查询",
        ));
    }
    if !profile.models.is_empty() {
        if !profile.models.iter().any(|m| m.id == receipt.model) {
            return Err(GenError::rejected(
                "model_mismatch",
                "任务记录的模型已不在当前服务声明中，跳过恢复查询",
            ));
        }
    } else if !profile.model.trim().is_empty()
        && !receipt.model.is_empty()
        && profile.model.trim() != receipt.model
    {
        return Err(GenError::rejected(
            "model_mismatch",
            "默认模型已变更且与任务记录不符，跳过恢复查询",
        ));
    }
    let output = workflow
        .map(|plan| {
            if !matches!(profile.driver, Driver::Comfyui | Driver::Tela)
                || Some(plan.capability) != capability
                || !plan.capability.picture()
                || receipt.model != plan.model_id
                || receipt.external_id.is_empty()
                || receipt.external_id.len() > 240
                || matches!(receipt.external_id.as_str(), "." | "..")
                || !receipt
                    .external_id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-_:".contains(&c))
            {
                return Err(GenError::rejected(
                    "workflow_mismatch",
                    "原工作流与任务的模型、能力或任务标识不匹配，未查询",
                ));
            }
            if profile.driver == Driver::Tela {
                crate::flow::tela::verify_recovery(profile, plan)
                    .map_err(|m| GenError::rejected("workflow_mismatch", m))?;
                Ok(None)
            } else {
                crate::flow::recovery_output(profile, plan)
                    .map(Some)
                    .map_err(|m| GenError::rejected("workflow_mismatch", m))
            }
        })
        .transpose()?
        .flatten();
    let receipt_file = receipts_path().ok();
    let expected = match profile.driver {
        Driver::Comfyui if output.is_some() => Some(if capability.is_some_and(Capability::video) {
            MediaKind::Video
        } else {
            MediaKind::Image
        }),
        Driver::Plugin => Some(super::plugin::media_kind_for_model(profile, &receipt.model)),
        Driver::Comfyui => super::comfy::recovery_kind(profile, &receipt.model, capability)?,
        _ => Some(MediaKind::Video),
    };
    let media_kind = expected.unwrap_or(MediaKind::Video);
    event_loop()?.block_on(async {
        let wire = Wire::new_media(
            profile,
            media_kind,
            &|_| {},
            None,
            None,
            receipt.idempotency_key.clone(),
            receipt_file,
            Some(&receipt.model),
        )?;
        if wire.account != receipt.account_hash {
            return Err(GenError::rejected(
                "account_mismatch",
                if profile.driver == Driver::Plugin {
                    "凭据、服务地址或插件摘要已变更，跳过自动恢复查询"
                } else {
                    "凭据或服务地址已变更，跳过自动恢复查询"
                },
            ));
        }
        wire.id.replace(Some(receipt.external_id.clone()));
        if profile.driver == Driver::Plugin {
            return super::plugin::recover(&wire, &receipt.external_id, media_kind, stop).await;
        }
        let path = match profile.driver {
            Driver::Openai | Driver::Tela => format!("/v1/videos/{}", receipt.external_id),
            Driver::Comfyui => format!("/history/{}", receipt.external_id),
            Driver::Custom => profile
                .http
                .as_ref()
                .and_then(|h| h.poll_path.as_ref())
                .map(|p| p.replace("{id}", &receipt.external_id))
                .ok_or_else(|| GenError::rejected("no_poll_path", "此自定义接口未配置轮询路径"))?,
            Driver::Plugin => unreachable!(),
        };
        let req = wire
            .get(&path)
            .map_err(|m| GenError::rejected("invalid_path", m))?;
        match wire.response_checked(req).await? {
            Reply::Bytes(_) if profile.driver == Driver::Comfyui => Err(GenError::unknown(
                "invalid_json",
                "ComfyUI 历史记录格式异常",
            )),
            Reply::Bytes(b) => {
                wire.mark_succeeded();
                Ok(Some(b))
            }
            Reply::Json(state) => match profile.driver {
                Driver::Openai | Driver::Tela => {
                    super::compatible::recover(&wire, &receipt.external_id, &state).await
                }
                Driver::Custom => super::custom::recover(&wire, &receipt.external_id, &state).await,
                Driver::Comfyui => {
                    super::comfy::result_from_history(
                        &wire,
                        &receipt.external_id,
                        &state,
                        expected,
                        output.as_deref(),
                    )
                    .await
                }
                Driver::Plugin => unreachable!(),
            },
        }
    })
}
