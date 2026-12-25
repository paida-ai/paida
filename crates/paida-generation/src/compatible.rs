//! OpenAI-compatible image endpoints, multipart video providers and Tela serve.
use crate::{
    AudioControl, Capability, Driver, Input, Result,
    client::{GenError, Reply, Wire},
    custom, template,
};
use reqwest::multipart::Form;
use serde_json::{Map, Value, json};

pub async fn execute(w: &Wire<'_>, input: &Input) -> std::result::Result<Vec<u8>, GenError> {
    let tela = w.p.driver == Driver::Tela;
    let mode = input.capability;
    if !mode.picture() {
        return Err(GenError::rejected(
            "unsupported_capability",
            if mode == Capability::Chat {
                "文本对话模型不能进入图片或视频接口"
            } else {
                "独立音频能力请使用音频接口"
            },
        ));
    }
    let mut fields = Map::from_iter(w.p.options.clone());
    fields.insert("prompt".into(), json!(input.prompt));
    let active_model = w.active_model();
    if !active_model.trim().is_empty() {
        fields.insert("model".into(), json!(active_model));
    }
    if let Some(size) = input.dimensions.or(w.p.size) {
        fields.insert(
            "size".into(),
            json!(format!("{}x{}", size.width, size.height)),
        );
    }
    if let Some(extras) = w.extras {
        if let Some(ratio) = extras
            .aspect_ratio
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            fields.insert("aspect_ratio".into(), json!(ratio));
        }
        if let Some(res) = extras
            .resolution
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            fields.insert("resolution".into(), json!(res));
        }
        // Only emit `generate_audio` when the selected video model declares `Toggle`.
        if let Some(audio) = extras.generate_audio
            && mode.video()
            && w.p
                .find_model_for(active_model, mode)
                .is_some_and(|m| m.audio_control == AudioControl::Toggle)
        {
            fields.insert("generate_audio".into(), json!(audio));
        }
    }
    if let Some(seed) = input.seed
        && (tela || !mode.mask())
    {
        fields.insert("seed".into(), json!(seed));
    }
    if mode.video() {
        if let Some(seconds) = input.seconds.or(w.p.seconds) {
            if fields.contains_key("frames") {
                return Err(GenError::rejected(
                    "invalid_duration",
                    "请在帧数和秒数中只指定一项",
                ));
            }
            fields.insert("seconds".into(), json!(seconds));
        }
    } else {
        fields.insert("n".into(), json!(1));
        if tela {
            fields.insert("response_format".into(), json!("b64_json"));
        }
    }
    let path = match mode {
        Capability::Image => "/v1/images/generations",
        Capability::Edit | Capability::Inpaint | Capability::Panorama => "/v1/images/edits",
        Capability::Video
        | Capability::ImageToVideo
        | Capability::FirstLastFrame
        | Capability::ReferenceToVideo => "/v1/videos",
        Capability::Chat => {
            return Err(GenError::rejected(
                "unsupported_capability",
                "文本对话模型不能进入图片或视频接口",
            ));
        }
        Capability::Speech | Capability::Music | Capability::SoundEffect => {
            return Err(GenError::rejected(
                "unsupported_capability",
                "独立音频能力请使用音频接口",
            ));
        }
    };
    let req = w
        .post(path)
        .map_err(|m| GenError::rejected("invalid_path", m))?;
    let last_frame = w.extras.and_then(|e| e.last_frame.as_deref());
    let req = if tela || mode == Capability::Image {
        if tela && mode == Capability::FirstLastFrame {
            if let Some(first) = input.images.first() {
                fields.insert("first_frame".into(), json!(template::image_url(first)));
            }
            if let Some(last) = last_frame.or_else(|| input.images.get(1).map(Vec::as_slice)) {
                fields.insert("last_frame".into(), json!(template::image_url(last)));
            }
        } else if tela && mode == Capability::ReferenceToVideo && !input.images.is_empty() {
            fields.insert(
                "refs".into(),
                json!(
                    input
                        .images
                        .iter()
                        .map(|x| template::image_url(x))
                        .collect::<Vec<_>>()
                ),
            );
        } else {
            if input.images.len() == 1 {
                let field = if mode.video() {
                    "input_reference"
                } else {
                    "image"
                };
                fields.insert(field.into(), json!(template::image_url(&input.images[0])));
            } else if input.images.len() > 1 {
                fields.insert(
                    "refs".into(),
                    json!(
                        input
                            .images
                            .iter()
                            .map(|x| template::image_url(x))
                            .collect::<Vec<_>>()
                    ),
                );
            }
            if let Some(last) = last_frame {
                fields.insert("last_frame".into(), json!(template::image_url(last)));
            }
        }
        if let Some(mask) = &input.mask {
            fields.insert("mask".into(), json!(template::image_url(mask)));
        }
        req.json(&fields)
    } else {
        let mut form = Form::new();
        for (k, v) in fields {
            if k.contains(['\r', '\n', '"']) {
                return Err(GenError::rejected("invalid_field", "表单字段名称无效"));
            }
            form = form.text(
                k,
                v.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string()),
            );
        }
        for (i, bytes) in input.images.iter().enumerate() {
            let key = if mode == Capability::FirstLastFrame && i == 1 {
                "last_frame"
            } else if mode == Capability::ReferenceToVideo {
                "reference_images[]"
            } else if mode.video() {
                "input_reference"
            } else if input.images.len() > 1 {
                "image[]"
            } else {
                "image"
            };
            form = form.part(
                key,
                custom::part(bytes, &format!("input-{i}.png"))
                    .map_err(|m| GenError::rejected("upload_encode", m))?,
            );
        }
        if let Some(last) = last_frame {
            form = form.part(
                "last_frame",
                custom::part(last, "last-frame.png")
                    .map_err(|m| GenError::rejected("upload_encode", m))?,
            );
        }
        if let Some(mask) = &input.mask {
            form = form.part(
                "mask",
                custom::part(mask, "mask.png")
                    .map_err(|m| GenError::rejected("upload_encode", m))?,
            );
        }
        req.multipart(form)
    };
    let data = match w.response_checked(req).await? {
        Reply::Bytes(b) => return Ok(b),
        Reply::Json(v) => v,
    };
    if !mode.video() || has_media(&data) {
        return extract(w, &data)
            .await
            .map_err(|m| GenError::unknown("download_failed", m));
    }
    let id = w
        .accepted(data.get("id").and_then(template::text_id).ok_or_else(|| {
            GenError::unknown("missing_job_id", "服务未返回视频任务编号，未自动重发")
        })?)
        .map_err(|m| GenError::unknown("invalid_job_id", m))?;
    let path = format!("/v1/videos/{id}");
    let mut state = data;
    loop {
        match state["status"]
            .as_str()
            .unwrap_or("queued")
            .to_ascii_lowercase()
            .as_str()
        {
            "completed" | "succeeded" | "success" | "done" => {
                // Persist `Succeeded` BEFORE downloading media bytes.
                w.mark_succeeded();
                if has_media(&state) {
                    return extract(w, &state)
                        .await
                        .map_err(|m| GenError::unknown("download_failed", m));
                }
                let content_req = w
                    .get(&format!("{path}/content"))
                    .map_err(|m| GenError::unknown("invalid_path", m))?;
                return w
                    .fetch(content_req)
                    .await
                    .map_err(|m| GenError::unknown("download_failed", m));
            }
            "error" | "failed" | "canceled" | "cancelled" | "expired" | "rejected" => {
                w.mark_failed();
                return Err(GenError::unknown(
                    "remote_failed",
                    "视频任务失败或已取消，请在外部服务核对",
                ));
            }
            _ => {}
        }
        w.note("外部服务制作视频", custom::percent(&state["progress"]));
        w.pause().await;
        state = match w.poll_get(&path).await? {
            Reply::Bytes(b) => {
                w.mark_succeeded();
                return Ok(b);
            }
            Reply::Json(v) => v,
        };
        if state.get("status").is_none() {
            return Err(GenError::unknown("missing_status", "轮询结果缺少视频状态"));
        }
    }
}

fn first(v: &Value) -> &Value {
    v.pointer("/data/0").unwrap_or(v)
}
fn has_media(v: &Value) -> bool {
    ["url", "video_url", "b64_json"]
        .iter()
        .any(|k| first(v)[k].is_string())
}
async fn extract(w: &Wire<'_>, v: &Value) -> Result<Vec<u8>> {
    let v = first(v);
    if let Some(raw) = v["b64_json"].as_str() {
        return template::decode(raw, w.media_limit());
    }
    if let Some(url) = v["url"].as_str().or_else(|| v["video_url"].as_str()) {
        return w.download(url).await;
    }
    Err("未收到有效素材，请检查接口返回格式".into())
}

pub async fn recover(
    w: &Wire<'_>,
    id: &str,
    state: &Value,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    let status = state["status"].as_str().unwrap_or("").to_ascii_lowercase();
    match status.as_str() {
        "completed" | "succeeded" | "success" | "done" => {
            w.mark_succeeded();
            if has_media(state) {
                let bytes = extract(w, state)
                    .await
                    .map_err(|m| GenError::unknown("download_failed", m))?;
                return Ok(Some(bytes));
            }
            let content_req = w
                .get(&format!("/v1/videos/{id}/content"))
                .map_err(|m| GenError::unknown("invalid_path", m))?;
            let bytes = w
                .fetch(content_req)
                .await
                .map_err(|m| GenError::unknown("download_failed", m))?;
            Ok(Some(bytes))
        }
        "failed" | "error" | "canceled" | "cancelled" | "expired" | "rejected" => {
            w.mark_failed();
            Err(GenError::unknown("remote_failed", "外部任务已失败或取消"))
        }
        _ if has_media(state) => {
            w.mark_succeeded();
            let bytes = extract(w, state)
                .await
                .map_err(|m| GenError::unknown("download_failed", m))?;
            Ok(Some(bytes))
        }
        _ => Ok(None),
    }
}
