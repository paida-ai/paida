//! Independent external audio generation (`Speech`, `Music`, `SoundEffect`).
//! Standard OpenAI driver supports `Speech` via `POST <base>/audio/speech` with
//! binary output; `Driver::Plugin` supports all plugin-declared audio capabilities.
use crate::{
    Capability, Driver, Observer, Profile, Result, check_stop,
    client::{
        AUDIO_LIMIT, GenError, MediaKind, Reply, Wire, ensure_no_pending_duplicate, event_loop,
        receipts_path, sha256_hex,
    },
    plugin::{self, PluginMediaRequest},
    validate_profile, validate_voice_selection,
};
use serde_json::json;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::time::{sleep, timeout};

const MAX_AUDIO_PROMPT_BYTES: usize = 8192;
const MAX_SPEECH_BODY_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct AudioRequest {
    pub capability: Capability,
    pub model: Option<String>,
    pub prompt: String,
    pub voice: Option<String>,
    pub seconds: Option<u32>,
    pub idempotency_key: Option<String>,
}

fn audio_idempotency_key(service_id: &str, model: &str, input: &AudioRequest) -> String {
    let mut payload = Vec::new();
    for part in [
        service_id,
        model,
        input.capability.label(),
        input.prompt.as_str(),
        input.voice.as_deref().unwrap_or(""),
    ] {
        payload.extend_from_slice(&(part.len() as u64).to_be_bytes());
        payload.extend_from_slice(part.as_bytes());
    }
    payload.extend_from_slice(&input.seconds.unwrap_or(0).to_be_bytes());
    sha256_hex(&payload)
}

/// Validates capability, driver support, model selection, prompt, voice, duration,
/// idempotency key, and (for plugins) pinned digest + hook parameter limits before
/// any network submission.
pub fn validate_audio_request(profile: &Profile, input: &AudioRequest) -> Result<()> {
    validate_profile(profile)?;
    if !input.capability.audio() {
        return Err("音频接口仅支持语音合成、音乐生成或音效生成能力".into());
    }
    match profile.driver {
        Driver::Openai => {
            if input.capability != Capability::Speech {
                return Err("OpenAI 兼容驱动目前仅支持语音合成，不支持音乐或音效生成".into());
            }
        }
        Driver::Plugin => {}
        Driver::Tela | Driver::Custom | Driver::Comfyui => {
            return Err("当前服务驱动不支持独立音频生成".into());
        }
    }
    let model = profile.select_model(input.capability, input.model.as_deref())?;
    if input.prompt.trim().is_empty() || input.prompt.len() > MAX_AUDIO_PROMPT_BYTES {
        return Err("请输入不超过 8192 字节的音频生成文本或提示词".into());
    }
    if let Some(ref key) = input.idempotency_key
        && (key.trim().is_empty() || key.len() > 256 || key.chars().any(char::is_control))
    {
        return Err("幂等标识格式无效".into());
    }
    if input.voice.is_some() && input.capability != Capability::Speech && model.voices.is_empty() {
        return Err("仅语音合成模型支持指定音色".into());
    }
    validate_voice_selection(&model, input.voice.as_deref())?;
    if let Some(secs) = input.seconds
        && !(1..=600).contains(&secs)
    {
        return Err("音频时长应在 1 到 600 秒之间".into());
    }
    if profile.driver == Driver::Openai && input.seconds.is_some() {
        return Err("OpenAI 语音合成接口不支持指定固定时长".into());
    }
    if profile.driver == Driver::Plugin {
        let stop = AtomicBool::new(false);
        let params = plugin::provider_parameters(
            profile,
            &json!({
                "model": model.id,
                "capability": input.capability,
            }),
            &stop,
        )?;
        if let Some(voice) = input.voice.as_deref()
            && let Some(voices) = params.get("voices").and_then(serde_json::Value::as_array)
            && !voices.is_empty()
            && !voices.iter().any(|v| v.as_str() == Some(voice))
        {
            return Err(format!("所选插件模型不支持音色 {voice}"));
        }
        if let Some(secs) = input.seconds {
            if let Some(durations) = params
                .get("durations")
                .and_then(serde_json::Value::as_array)
                && !durations.is_empty()
            {
                if !durations
                    .iter()
                    .any(|d| d.as_u64() == Some(u64::from(secs)))
                {
                    return Err(format!("所选插件模型不支持 {secs} 秒音频时长"));
                }
            } else if input.capability == Capability::Speech {
                return Err("当前语音合成模型不支持指定固定时长".into());
            }
        }
    }
    Ok(())
}

/// Executes an independent external audio generation request using operator-owned
/// credentials and transport. Paid POSTs are never retried automatically.
pub fn generate_audio(
    profile: &Profile,
    input: AudioRequest,
    stop: &AtomicBool,
    observer: &Observer<'_>,
) -> std::result::Result<Vec<u8>, GenError> {
    check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
    validate_audio_request(profile, &input)
        .map_err(|m| GenError::rejected("preflight_failed", m))?;
    let selected = profile
        .select_model(input.capability, input.model.as_deref())
        .map_err(|m| GenError::rejected("preflight_failed", m))?;
    let model_id = if !profile.models.is_empty() || input.model.is_some() {
        selected.id.as_str()
    } else {
        profile.model.as_str()
    };
    let idem = input
        .idempotency_key
        .clone()
        .unwrap_or_else(|| audio_idempotency_key(&profile.id, model_id, &input));
    let receipt_file = receipts_path().ok();
    event_loop()?.block_on(async {
        let wire = Wire::new_media(
            profile,
            MediaKind::Audio,
            observer,
            None,
            None,
            idem.clone(),
            receipt_file,
            Some(model_id),
        )?;
        ensure_no_pending_duplicate(&wire, model_id, &idem)?;
        check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
        wire.note("提交到音频服务", None);
        let run = async {
            match profile.driver {
                Driver::Openai => {
                    execute_openai_speech(&wire, model_id, &selected.voices, &input).await
                }
                Driver::Plugin => {
                    let req = PluginMediaRequest {
                        capability: input.capability,
                        model: model_id,
                        prompt: &input.prompt,
                        negative_prompt: None,
                        aspect_ratio: None,
                        resolution: None,
                        seconds: input.seconds,
                        voice: input.voice.as_deref(),
                        generate_audio: None,
                        performance_mode: None,
                        lip_sync_window: None,
                        images: &[],
                        mask: None,
                        media_kind: MediaKind::Audio,
                    };
                    plugin::execute_media(&wire, req, stop).await
                }
                _ => Err(GenError::rejected(
                    "unsupported_audio_driver",
                    "当前服务驱动不支持独立音频生成",
                )),
            }
        };
        let cancelled = async {
            while !stop.load(Ordering::Acquire) {
                sleep(Duration::from_millis(70)).await;
            }
        };
        let bytes = match tokio::select! {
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
                        "音频生成请求超时，请核对外部任务，避免重复计费",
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
        wire.note("核对音频结果", Some(98));
        Ok(bytes)
    })
}

async fn execute_openai_speech(
    wire: &Wire<'_>,
    model_id: &str,
    declared_voices: &[String],
    input: &AudioRequest,
) -> std::result::Result<Vec<u8>, GenError> {
    if input.capability != Capability::Speech {
        return Err(GenError::rejected(
            "unsupported_capability",
            "OpenAI 兼容驱动仅支持语音合成",
        ));
    }
    let voice = input
        .voice
        .as_deref()
        .or_else(|| declared_voices.first().map(String::as_str))
        .unwrap_or("alloy");
    let body = json!({
        "model": model_id,
        "input": input.prompt,
        "voice": voice,
    });
    let body_bytes = serde_json::to_vec(&body)
        .map_err(|_| GenError::rejected("body_encode", "语音请求编码失败"))?;
    if body_bytes.len() > MAX_SPEECH_BODY_BYTES {
        return Err(GenError::rejected("body_limit", "语音请求体超出大小限制"));
    }
    let req = wire
        .post("audio/speech")
        .map_err(|m| GenError::rejected("invalid_path", m))?
        .json(&body);
    match wire.response_checked(req).await? {
        Reply::Bytes(bytes) => {
            if bytes.len() > AUDIO_LIMIT {
                return Err(GenError::unknown("payload_limit", "返回音频超出大小限制"));
            }
            Ok(bytes)
        }
        Reply::Json(_) => Err(GenError::unknown(
            "unexpected_response",
            "语音服务未返回二进制音频数据",
        )),
    }
}
