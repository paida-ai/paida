//! Configurable JSON/multipart POST, optional ID-based polling and result fetch.
use crate::{
    Input, Profile, Result,
    client::{GenError, Reply, Wire},
    template::{self, Bindings},
};
use reqwest::multipart::{Form, Part};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    #[default]
    Json,
    Multipart,
}

fn state_key() -> String {
    "/status".into()
}
fn id_key() -> String {
    "/id".into()
}
fn progress_key() -> String {
    "/progress".into()
}
fn success() -> Vec<String> {
    [
        "succeeded",
        "complete",
        "completed",
        "success",
        "done",
        "finished",
    ]
    .map(String::from)
    .into()
}
fn failure() -> Vec<String> {
    [
        "failed",
        "error",
        "cancelled",
        "canceled",
        "expired",
        "rejected",
    ]
    .map(String::from)
    .into()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpMapping {
    pub submit_path: String,
    #[serde(default)]
    pub encoding: Encoding,
    /// A JSON object. Exact string leaves are replaced with typed inputs.
    pub body: Value,
    #[serde(default)]
    pub poll_path: Option<String>,
    #[serde(default = "id_key")]
    pub id: String,
    #[serde(default = "state_key")]
    pub status: String,
    #[serde(default = "progress_key")]
    pub progress: String,
    #[serde(default = "success")]
    pub completed: Vec<String>,
    #[serde(default = "failure")]
    pub failed: Vec<String>,
    #[serde(default)]
    pub content_path: Option<String>,
    #[serde(default)]
    pub result_url: Option<String>,
    #[serde(default)]
    pub result_base64: Option<String>,
    #[serde(default)]
    pub cancel_path: Option<String>,
    #[serde(default)]
    pub cancel_delete: bool,
    #[serde(default)]
    pub check_path: Option<String>,
}

impl HttpMapping {
    pub fn simple(path: &str) -> Self {
        serde_json::from_value(json!({
            "submit_path":path,"body":{"model":"{{model}}","prompt":"{{prompt}}"},
            "result_url":"/data/0/url","result_base64":"/data/0/b64_json"
        }))
        .expect("static mapping")
    }
    pub fn validate(&self, p: &Profile) -> Result<()> {
        for path in [
            Some(&self.submit_path),
            self.check_path.as_ref(),
            self.poll_path.as_ref(),
            self.content_path.as_ref(),
            self.cancel_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if path.is_empty()
                || path.starts_with("//")
                || path.contains("://")
                || path.contains(['?', '#', '\\'])
                || path.split('/').any(|s| s == ".." || s == ".")
            {
                return Err("自定义接口路径只能相对于设置的服务地址".into());
            }
        }
        if self.content_path.is_some() && self.poll_path.is_none()
            || self.cancel_path.is_some() && self.poll_path.is_none()
        {
            return Err("下载或取消路径需要轮询路径".into());
        }
        if [
            self.poll_path.as_ref(),
            self.content_path.as_ref(),
            self.cancel_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|v| !v.contains("{id}"))
        {
            return Err("轮询、内容和取消路径必须包含 {id}".into());
        }
        if [
            Some(&self.id),
            Some(&self.status),
            Some(&self.progress),
            self.result_url.as_ref(),
            self.result_base64.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|p| !p.starts_with('/'))
        {
            return Err("响应字段需使用以 / 开头的 JSON Pointer".into());
        }
        let mut keys = vec![];
        template::variables(&self.body, &mut keys);
        if !self.body.is_object() || !keys.contains(&"prompt") {
            return Err("请求体需要是包含 {{prompt}} 的对象".into());
        }
        if p.capabilities.iter().any(|c| c.reference()) && !template::uses_reference(&keys, 0) {
            return Err("该能力要求在请求体中绑定参考图".into());
        }
        if p.capabilities.iter().any(|c| c.mask())
            && !keys.iter().any(|k| matches!(*k, "mask" | "mask_base64"))
        {
            return Err("请在请求体中绑定蒙版".into());
        }
        Ok(())
    }
}

pub(crate) fn part(bytes: &[u8], name: &str) -> Result<Part> {
    Part::bytes(bytes.to_vec())
        .file_name(name.to_owned())
        .mime_str("image/png")
        .map_err(|_| "准备图片上传失败".into())
}
fn multipart(body: &Value, fields: &Bindings<'_>) -> Result<Form> {
    let mut form = Form::new();
    for (name, v) in body.as_object().ok_or("请求体必须为对象")? {
        if name.contains(['\r', '\n', '"']) {
            return Err("表单字段名称无效".into());
        }
        let inputs = &fields.input;
        match template::token(v) {
            Some("image") => {
                form = form.part(
                    name.clone(),
                    part(
                        inputs.images.first().ok_or("缺少参考图片")?,
                        "reference.png",
                    )?,
                )
            }
            Some("images") => {
                for (i, image) in inputs.images.iter().enumerate() {
                    form = form.part(name.clone(), part(image, &format!("reference-{i}.png"))?);
                }
            }
            Some("mask") => {
                form = form.part(
                    name.clone(),
                    part(inputs.mask.as_ref().ok_or("缺少蒙版")?, "mask.png")?,
                )
            }
            Some("last_frame") => {
                let last = fields
                    .extras
                    .and_then(|e| e.last_frame.as_deref())
                    .ok_or("缺少尾帧图片")?;
                form = form.part(name.clone(), part(last, "last-frame.png")?)
            }
            Some(k) if k.starts_with("image_") && k != "image_base64" => {
                let i = k[6..].parse::<usize>().map_err(|_| "参考图编号无效")?;
                form = form.part(
                    name.clone(),
                    part(
                        inputs.images.get(i).ok_or("缺少参考图片")?,
                        &format!("reference-{i}.png"),
                    )?,
                );
            }
            _ => {
                let v = fields.fill(v)?;
                form = form.text(
                    name.clone(),
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string()),
                );
            }
        }
    }
    Ok(form)
}

async fn result(w: &Wire<'_>, d: &Value, m: &HttpMapping) -> Result<Vec<u8>> {
    if let Some(s) = m
        .result_base64
        .as_deref()
        .and_then(|k| d.pointer(k))
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
    {
        return template::decode(s, w.media_limit());
    }
    if let Some(s) = m
        .result_url
        .as_deref()
        .and_then(|k| d.pointer(k))
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
    {
        return w.download(s).await;
    }
    Err("响应缺少配置的结果字段，请检查 JSON 映射".into())
}
pub fn percent(v: &Value) -> Option<u8> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim_end_matches('%').parse().ok())
        .map(|p| p.clamp(0., 100.) as u8)
}
pub async fn execute(w: &Wire<'_>, input: &Input) -> std::result::Result<Vec<u8>, GenError> {
    if !input.capability.picture() {
        return Err(GenError::rejected(
            "unsupported_capability",
            "文本对话与独立音频不能进入自定义图片或视频接口",
        ));
    }
    let m =
        w.p.http
            .as_ref()
            .ok_or_else(|| GenError::rejected("missing_mapping", "缺少 HTTP 映射"))?;
    let images: Vec<_> = input
        .images
        .iter()
        .map(|x| template::image_url(x))
        .collect();
    let encoded = input.mask.as_deref().map(template::image_url);
    let fields = Bindings {
        profile: w.p,
        input,
        extras: w.extras,
        images: &images,
        mask: encoded.as_deref(),
    };
    let post = w
        .post(&m.submit_path)
        .map_err(|msg| GenError::rejected("invalid_path", msg))?;
    let post = match m.encoding {
        Encoding::Json => post.json(
            &fields
                .fill(&m.body)
                .map_err(|msg| GenError::rejected("template_error", msg))?,
        ),
        Encoding::Multipart => post.multipart(
            multipart(&m.body, &fields).map_err(|msg| GenError::rejected("template_error", msg))?,
        ),
    };
    let first = match w.response_checked(post).await? {
        Reply::Bytes(b) => return Ok(b),
        Reply::Json(v) => v,
    };
    let Some(path) = &m.poll_path else {
        return result(w, &first, m)
            .await
            .map_err(|msg| GenError::unknown("download_failed", msg));
    };
    let Some(job) = first.pointer(&m.id).and_then(template::text_id) else {
        return result(w, &first, m)
            .await
            .map_err(|msg| GenError::unknown("download_failed", msg));
    };
    let id = w
        .accepted(job)
        .map_err(|msg| GenError::unknown("invalid_job_id", msg))?;
    let status_path = path.replace("{id}", &id);
    let mut d = first;
    loop {
        if let Some(state) = d.pointer(&m.status).and_then(template::text_id) {
            if m.failed.iter().any(|v| v.eq_ignore_ascii_case(&state)) {
                w.mark_failed();
                return Err(GenError::unknown(
                    "remote_failed",
                    "外部任务未完成，请在服务端核对",
                ));
            }
            if m.completed.iter().any(|v| v.eq_ignore_ascii_case(&state)) {
                w.mark_succeeded();
                if let Some(path) = &m.content_path {
                    let req = w
                        .get(&path.replace("{id}", &id))
                        .map_err(|msg| GenError::unknown("invalid_path", msg))?;
                    return w
                        .fetch(req)
                        .await
                        .map_err(|msg| GenError::unknown("download_failed", msg));
                }
                return result(w, &d, m)
                    .await
                    .map_err(|msg| GenError::unknown("download_failed", msg));
            }
        }
        w.note("外部服务处理中", d.pointer(&m.progress).and_then(percent));
        w.pause().await;
        d = match w.poll_get(&status_path).await? {
            Reply::Bytes(b) => {
                w.mark_succeeded();
                return Ok(b);
            }
            Reply::Json(v) => v,
        };
        if d.pointer(&m.status).is_none() {
            return Err(GenError::unknown("missing_status", "轮询结果缺少状态字段"));
        }
    }
}

pub async fn recover(
    w: &Wire<'_>,
    id: &str,
    state: &Value,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    let m =
        w.p.http
            .as_ref()
            .ok_or_else(|| GenError::rejected("missing_mapping", "缺少 HTTP 映射"))?;
    if let Some(status) = state.pointer(&m.status).and_then(template::text_id) {
        if m.failed.iter().any(|v| v.eq_ignore_ascii_case(&status)) {
            w.mark_failed();
            return Err(GenError::unknown(
                "remote_failed",
                "外部任务未完成，请在服务端核对",
            ));
        }
        if m.completed.iter().any(|v| v.eq_ignore_ascii_case(&status)) {
            w.mark_succeeded();
            if let Some(content) = &m.content_path {
                let req = w
                    .get(&content.replace("{id}", id))
                    .map_err(|msg| GenError::unknown("invalid_path", msg))?;
                let bytes = w
                    .fetch(req)
                    .await
                    .map_err(|msg| GenError::unknown("download_failed", msg))?;
                return Ok(Some(bytes));
            }
            let bytes = result(w, state, m)
                .await
                .map_err(|msg| GenError::unknown("download_failed", msg))?;
            return Ok(Some(bytes));
        }
        return Ok(None);
    }
    Err(GenError::unknown("missing_status", "恢复查询缺少状态字段"))
}
