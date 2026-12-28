use crate::{Input, PerformanceMode, Profile, RequestExtras, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

pub fn image_url(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(bytes))
}
pub fn decode(raw: &str, limit: usize) -> Result<Vec<u8>> {
    let raw = if raw.starts_with("data:") {
        let (mime, value) = raw.split_once(',').ok_or("无效的内嵌素材")?;
        if !(mime.starts_with("data:image/") || mime.starts_with("data:video/"))
            || !mime.ends_with(";base64")
        {
            return Err("结果必须是图片或视频".into());
        }
        value
    } else {
        raw
    };
    if raw.len() > limit.div_ceil(3) * 4 {
        return Err("编码后的素材超过大小限制".into());
    }
    let bytes = STANDARD
        .decode(raw.as_bytes())
        .map_err(|_| "无效的 Base64 素材")?;
    if bytes.is_empty() || bytes.len() > limit {
        return Err("服务返回的媒体数据为空或过大".into());
    }
    Ok(bytes)
}

pub fn text_id(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
pub fn field(raw: &str) -> Option<&str> {
    raw.strip_prefix("{{")?.strip_suffix("}}")
}
pub fn token(v: &Value) -> Option<&str> {
    field(v.as_str()?)
}
pub fn variables<'a>(raw: &'a Value, out: &mut Vec<&'a str>) {
    match raw {
        Value::Array(items) => {
            for v in items {
                variables(v, out)
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                variables(v, out)
            }
        }
        _ => {
            if let Some(key) = token(raw) {
                out.push(key)
            }
        }
    }
}
/// Exact JSON values only. Do not parse scripts, substitute into keys, or
/// interpret placeholders inside the prompt or returned data.
pub struct Bindings<'a> {
    pub profile: &'a Profile,
    pub input: &'a Input,
    pub extras: Option<&'a RequestExtras>,
    pub images: &'a [String],
    pub mask: Option<&'a str>,
}
impl Bindings<'_> {
    fn value(&self, key: &str) -> Result<Value> {
        let input = self.input;
        let dims = input.dimensions.or(self.profile.size);
        let model = self
            .extras
            .and_then(|e| e.model_override.as_deref())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.profile.model);
        let image = |index: usize| {
            self.images
                .get(index)
                .map(|s| json!(s))
                .ok_or_else(|| format!("缺少第 {} 张参考图", index.saturating_add(1)))
        };
        Ok(match key {
            "prompt" => json!(input.prompt),
            "negative_prompt" => json!(
                self.extras
                    .and_then(|e| e.negative_prompt.as_deref())
                    .map(str::trim)
                    .unwrap_or("")
            ),
            "model" => json!(model),
            "task" => json!(input.capability),
            "width" => json!(dims.ok_or("接口需要指定宽度")?.width),
            "height" => json!(dims.ok_or("接口需要指定高度")?.height),
            "size" => {
                let d = dims.ok_or("接口需要指定分辨率")?;
                json!(format!("{}x{}", d.width, d.height))
            }
            "aspect_ratio" => json!(
                self.extras
                    .and_then(|e| e.aspect_ratio.as_deref())
                    .ok_or("接口需要指定画幅比例")?
            ),
            "resolution" => json!(
                self.extras
                    .and_then(|e| e.resolution.as_deref())
                    .ok_or("接口需要指定分辨率档位")?
            ),
            "generate_audio" => json!(self.extras.and_then(|e| e.generate_audio).unwrap_or(false)),
            "performance_mode" => json!(
                self.extras
                    .and_then(|e| e.performance_mode)
                    .unwrap_or(PerformanceMode::Auto)
            ),
            "last_frame" => json!(
                self.extras
                    .and_then(|e| e.last_frame.as_deref())
                    .map(image_url)
                    .ok_or("缺少尾帧图片")?
            ),
            "seconds" => json!(
                input
                    .seconds
                    .or(self.profile.seconds)
                    .ok_or("接口需要指定时长")?
            ),
            "seed" => json!(input.seed.ok_or("接口要求随机种子")?),
            "image" => image(0)?,
            "images" => json!(self.images),
            "mask" => json!(self.mask.ok_or("缺少蒙版")?),
            "image_base64" => json!(STANDARD.encode(input.images.first().ok_or("缺少参考图片")?)),
            "mask_base64" => json!(STANDARD.encode(input.mask.as_ref().ok_or("缺少蒙版")?)),
            k if k.starts_with("image_") => {
                image(k[6..].parse::<usize>().map_err(|_| "无效图片序号")?)?
            }
            _ => return Err("无法识别的服务参数占位符".into()),
        })
    }
    pub fn fill(&self, raw: &Value) -> Result<Value> {
        Ok(match raw {
            Value::Array(items) => {
                Value::Array(items.iter().map(|v| self.fill(v)).collect::<Result<_>>()?)
            }
            Value::Object(map) => {
                let mut out = serde_json::Map::new();
                for (k, v) in map {
                    out.insert(k.clone(), self.fill(v)?);
                }
                Value::Object(out)
            }
            _ => match token(raw) {
                Some(k) => self.value(k)?,
                None => raw.clone(),
            },
        })
    }
}
pub fn uses_reference(keys: &[&str], i: usize) -> bool {
    keys.contains(&"images")
        || i == 0 && (keys.contains(&"image") || keys.contains(&"image_base64"))
        || keys.iter().any(|k| {
            k.strip_prefix("image_")
                .and_then(|s| s.parse::<usize>().ok())
                == Some(i)
        })
}
