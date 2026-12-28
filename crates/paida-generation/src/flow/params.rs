//! The small public value vocabulary is independent of raw ComfyUI inputs.
use super::*;

pub(super) fn safe_text(s: &str, max: usize) -> bool {
    let lower = s.to_ascii_lowercase();
    !s.trim().is_empty()
        && s.len() <= max
        && s.trim() == s
        && !s.chars().any(char::is_control)
        && !lower.starts_with("sk-")
        && ![
            ".safetensors",
            ".ckpt",
            ".gguf",
            ".pt",
            ".pth",
            ".onnx",
            ".wav",
            ".mp4",
            ".jpg",
            ".jpeg",
            ".png",
            ".webp",
            ".json",
        ]
        .iter()
        .any(|extension| lower.ends_with(extension))
        && !s.contains(['/', '\\', '{', '}', '?', '#', '<', '>'])
        && ![
            "data:",
            "bearer ",
            "authorization",
            "api_key",
            "api-key",
            "password",
            "://",
            "file:",
        ]
        .iter()
        .any(|pattern| lower.contains(pattern))
}

pub(super) fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
pub fn protected_input(name: &str) -> bool {
    let key = name.to_ascii_lowercase();
    [
        "url",
        "api_key",
        "apikey",
        "auth",
        "credential",
        "password",
        "secret",
        "access_token",
        "auth_token",
        "refresh_token",
        "header",
        "path",
        "folder",
        "filename",
        "directory",
        "script",
        "command",
        "expression",
        "python",
        "code",
        "class_type",
        "unet_name",
        "vae_name",
        "clip_name",
        "ckpt_name",
        "lora_name",
        "model_name",
        "upscaler_model",
        "upscale_model",
        "control_net_name",
    ]
    .iter()
    .any(|s| key.contains(s))
        || matches!(
            key.as_str(),
            "model"
                | "token"
                | "image"
                | "audio"
                | "video"
                | "mask"
                | "file"
                | "address"
                | "server"
                | "endpoint"
                | "prompt_id"
        )
}

pub(super) fn scalar(v: &Value) -> bool {
    match v {
        Value::Bool(_) => true,
        Value::Number(n) => n
            .as_f64()
            .is_some_and(|f| f.is_finite() && f.abs() <= 9_007_199_254_740_991.0),
        Value::String(s) => safe_text(s, 128),
        _ => false,
    }
}

pub(super) fn read_variant<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<String, D::Error> {
    let key = String::deserialize(d)?;
    if !key.is_empty() && (!id(&key) || !safe_text(&key, 64)) {
        return Err(serde::de::Error::custom("工作流标识格式无效"));
    }
    Ok(key)
}

pub(super) fn read_overrides<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<String, Value>, D::Error> {
    read_map(d, 64)
}

pub(super) fn read_defaults<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<String, Value>, D::Error> {
    // Standard defaults can be inferred independently from the row tables.
    read_map(d, 69)
}

fn read_map<'de, D: serde::Deserializer<'de>>(
    d: D,
    max: usize,
) -> std::result::Result<BTreeMap<String, Value>, D::Error> {
    let values = BTreeMap::<String, Value>::deserialize(d)?;
    if values.len() > max
        || values
            .iter()
            .any(|(k, v)| !id(k) || protected_input(k) || !scalar(v))
    {
        return Err(serde::de::Error::custom(
            "工作流覆盖值仅接受已声明的标量参数",
        ));
    }
    Ok(values)
}

pub(super) fn read_labels<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<String, String>, D::Error> {
    let labels = BTreeMap::<String, String>::deserialize(d)?;
    if labels.len() > 69
        || labels
            .iter()
            .any(|(k, v)| !id(k) || protected_input(k) || !safe_text(v, 128))
    {
        return Err(serde::de::Error::custom("工作流参数显示名无效"));
    }
    Ok(labels)
}

pub(super) fn override_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type":"object",
        "maxProperties":64,
        "propertyNames":{"pattern":"^[a-zA-Z0-9_-]{1,64}$"},
        "additionalProperties":{"type":["number","boolean","string"],"maxLength":128}
    })
}

impl WorkflowParameter {
    pub fn standard(&self) -> bool {
        matches!(
            self.key.as_str(),
            "seconds" | "resolution" | "aspect_ratio" | "seed" | "generate_audio"
        )
    }

    pub(super) fn bounded(&self) -> Result<()> {
        if !id(&self.key)
            || !safe_text(&self.label, 128)
            || protected_input(&self.key)
            || matches!(
                self.key.as_str(),
                "prompt"
                    | "negative_prompt"
                    | "width"
                    | "height"
                    | "frames"
                    | "last_index"
                    | "fps"
                    | "ratio_label"
                    | "megapixels"
                    | "first_frame"
                    | "last_frame"
                    | "images"
            )
        {
            return Err("参数名或显示名无效，请勿使用路径、密钥或系统保留字段".into());
        }
        if !scalar(&self.default)
            || self.choices.len() > 128
            || self.choices.iter().any(|v| !scalar(v))
        {
            return Err("默认值和选项只能包含简短、安全的数字、开关或枚举文字".into());
        }
        Ok(())
    }

    pub(super) fn check_definition(&self) -> Result<()> {
        self.bounded()?;
        let numeric = self.default.is_number() || self.key == "seed";
        if [self.min, self.max, self.step]
            .into_iter()
            .flatten()
            .any(|v| !numeric || !v.is_finite() || v.abs() > 9_007_199_254_740_991.0)
            || self.min.zip(self.max).is_some_and(|(l, h)| l > h)
            || self.step.is_some_and(|s| s <= 0.0)
        {
            return Err(format!("{}的范围或步长无效", self.label));
        }
        if !self.standard()
            && self.placement != Placement::Fixed
            && self.choices.is_empty()
            && (self.default.is_string() || (numeric && (self.min.is_none() || self.max.is_none())))
        {
            return Err(format!("{}需声明可用选项或数值范围", self.label));
        }
        self.check_value(&self.default, false)?;
        for (i, value) in self.choices.iter().enumerate() {
            if self.choices[..i].contains(value) {
                return Err(format!("{}含有重复选项", self.label));
            }
            self.check_value(value, false)?;
        }
        Ok(())
    }

    pub(super) fn check_value(&self, value: &Value, enforce_fixed: bool) -> Result<()> {
        let err = || format!("{}的值与类型、范围或可选项不符", self.label);
        if !scalar(value)
            || enforce_fixed && self.placement == Placement::Fixed && value != &self.default
            || !self.choices.is_empty() && !self.choices.contains(value)
        {
            return Err(err());
        }
        let valid_type = match self.key.as_str() {
            "seed" => value == "random" || value.as_u64().is_some_and(|v| u32::try_from(v).is_ok()),
            "seconds" => value.as_u64().is_some_and(|n| (1..=600).contains(&n)),
            "resolution" | "aspect_ratio" => value.is_string(),
            "generate_audio" => value.is_boolean(),
            _ if self.default.is_i64() || self.default.is_u64() => {
                value.is_i64()
                    || value.is_u64()
                    || self.step.is_some_and(|v| v.fract() != 0.) && value.is_number()
            }
            _ => {
                value.is_number() && self.default.is_number()
                    || value.is_boolean() && self.default.is_boolean()
                    || value.is_string() && self.default.is_string()
            }
        };
        if !valid_type {
            return Err(err());
        }
        if let Some(n) = value.as_f64() {
            if self.min.is_some_and(|min| n < min) || self.max.is_some_and(|max| n > max) {
                return Err(err());
            }
            if let Some(step) = self.step {
                let delta = (n - self.min.unwrap_or(0.0)) / step;
                if !delta.is_finite() || (delta - delta.round()).abs() > 1e-6 {
                    return Err(err());
                }
            }
        }
        Ok(())
    }
}
