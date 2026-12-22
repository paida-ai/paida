//! OpenAI-compatible image endpoints, multipart video providers and Tela serve.
use crate::{
    Capability, Driver, Input, Result,
    client::{Reply, Wire},
    custom, template,
};
use reqwest::multipart::Form;
use serde_json::{Map, Value, json};

pub async fn execute(w: &Wire<'_>, input: &Input) -> Result<Vec<u8>> {
    let tela = w.p.driver == Driver::Tela;
    let mode = input.capability;
    let mut fields = Map::from_iter(w.p.options.clone());
    fields.insert("prompt".into(), json!(input.prompt));
    if !w.p.model.trim().is_empty() {
        fields.insert("model".into(), json!(w.p.model));
    }
    if let Some(size) = input.dimensions.or(w.p.size) {
        fields.insert(
            "size".into(),
            json!(format!("{}x{}", size.width, size.height)),
        );
    }
    if let Some(seed) = input.seed
        && (tela || !mode.mask())
    {
        fields.insert("seed".into(), json!(seed));
    }
    if mode.video() {
        if let Some(seconds) = input.seconds.or(w.p.seconds) {
            if fields.contains_key("frames") {
                return Err("请在帧数和秒数中只指定一项".into());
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
        Capability::Video | Capability::ImageToVideo => "/v1/videos",
        _ => "/v1/images/edits",
    };
    let req = w.post(path)?;
    let req = if tela || mode == Capability::Image {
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
        if let Some(mask) = &input.mask {
            fields.insert("mask".into(), json!(template::image_url(mask)));
        }
        req.json(&fields)
    } else {
        let mut form = Form::new();
        for (k, v) in fields {
            if k.contains(['\r', '\n', '"']) {
                return Err("表单字段名称无效".into());
            }
            form = form.text(
                k,
                v.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string()),
            );
        }
        for (i, bytes) in input.images.iter().enumerate() {
            let key = if mode.video() {
                "input_reference"
            } else if input.images.len() > 1 {
                "image[]"
            } else {
                "image"
            };
            form = form.part(key, custom::part(bytes, &format!("input-{i}.png"))?);
        }
        if let Some(mask) = &input.mask {
            form = form.part("mask", custom::part(mask, "mask.png")?);
        }
        req.multipart(form)
    };
    let data = match w.response(req).await? {
        Reply::Bytes(b) => return Ok(b),
        Reply::Json(v) => v,
    };
    if !mode.video() {
        return extract(w, &data).await;
    }
    if has_media(&data) {
        return extract(w, &data).await;
    }
    let id = w.accepted(
        data.get("id")
            .and_then(template::text_id)
            .ok_or("服务未返回视频任务编号，未自动重发")?,
    )?;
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
                if has_media(&state) {
                    return extract(w, &state).await;
                }
                return w.fetch(w.get(&format!("{path}/content"))?).await;
            }
            "error" | "failed" | "canceled" | "cancelled" | "expired" | "rejected" => {
                return Err("视频任务失败或已取消，请在外部服务核对".into());
            }
            _ => {}
        }
        w.note("外部服务制作视频", custom::percent(&state["progress"]));
        w.pause().await;
        state = match w.response(w.get(&path)?).await? {
            Reply::Bytes(b) => return Ok(b),
            Reply::Json(v) => v,
        };
        if state.get("status").is_none() {
            return Err("轮询结果缺少视频状态".into());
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
