//! Pure parsing & draft helpers for per-model metadata editing (text protocol,
//! vision/tools toggles, token limits, independent audio voices/durations, and
//! video profile combination rows).
use paida_kit::chat::ChatProtocol;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalityChoice {
    Text,
    Audio,
    Image,
    Video,
}

impl ModalityChoice {
    pub const ALL: [Self; 4] = [Self::Text, Self::Audio, Self::Image, Self::Video];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "文本",
            Self::Audio => "音频",
            Self::Image => "图片",
            Self::Video => "视频",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioModeChoice {
    Speech,
    Music,
    SoundEffect,
}

impl AudioModeChoice {
    pub const ALL: [Self; 3] = [Self::Speech, Self::Music, Self::SoundEffect];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Speech => "语音合成",
            Self::Music => "音乐生成",
            Self::SoundEffect => "音效生成",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoProfileDraft {
    pub seconds: String,
    pub resolution: String,
    pub aspect_ratios: String,
}

impl VideoProfileDraft {
    pub fn parse(&self) -> Result<(u32, String, Vec<String>), String> {
        let seconds: u32 = self
            .seconds
            .trim()
            .parse()
            .map_err(|_| "视频规格时长需为 1 至 600 的整数秒".to_owned())?;
        if !(1..=600).contains(&seconds) {
            return Err("视频规格时长需在 1 至 600 秒之间".into());
        }
        let resolution = self.resolution.trim();
        if resolution.is_empty()
            || resolution.len() > 64
            || resolution.chars().any(char::is_control)
        {
            return Err("视频规格分辨率档位无效".into());
        }
        let ratios = parse_csv_strings(&self.aspect_ratios, 32, 32)?;
        Ok((seconds, resolution.to_owned(), ratios))
    }
}

/// Editable text-buffer snapshot for one model row inside the Settings drawer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelDraft {
    pub id: String,
    pub label: String,
    pub modality: ModalityChoice,
    pub protocol: ChatProtocol,
    pub supports_vision: bool,
    pub supports_tools: bool,
    pub context_window: String,
    pub max_output_tokens: String,
    pub voices: String,
    pub durations: String,
    pub aspect_ratios: String,
    pub resolutions: String,
    pub max_input_images: String,
    pub max_input_videos: String,
    pub new_video_profile: VideoProfileDraft,
}

impl ModelDraft {
    pub fn empty(modality: ModalityChoice) -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            modality,
            protocol: ChatProtocol::ChatCompletions,
            supports_vision: false,
            supports_tools: false,
            context_window: String::new(),
            max_output_tokens: String::new(),
            voices: String::new(),
            durations: String::new(),
            aspect_ratios: String::new(),
            resolutions: String::new(),
            max_input_images: String::new(),
            max_input_videos: String::new(),
            new_video_profile: VideoProfileDraft::default(),
        }
    }
}

pub fn parse_opt_u64(raw: &str, field_name: &str) -> Result<Option<u64>, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let val: u64 = t.parse().map_err(|_| format!("{field_name}需为正整数"))?;
    if val == 0 {
        return Err(format!("{field_name}需大于 0"));
    }
    Ok(Some(val))
}

pub fn parse_opt_u32(raw: &str, field_name: &str) -> Result<Option<u32>, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let val: u32 = t.parse().map_err(|_| format!("{field_name}需为正整数"))?;
    if val == 0 {
        return Err(format!("{field_name}需大于 0"));
    }
    Ok(Some(val))
}

pub fn parse_opt_usize(raw: &str, field_name: &str, max: usize) -> Result<Option<usize>, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let val: usize = t.parse().map_err(|_| format!("{field_name}需为非负整数"))?;
    if val > max {
        return Err(format!("{field_name}不能超过 {max}"));
    }
    Ok(Some(val))
}

pub fn parse_csv_strings(
    raw: &str,
    max_len: usize,
    max_items: usize,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.len() > max_len || trimmed.chars().any(char::is_control) {
            return Err(format!("列表项 \"{trimmed}\" 格式无效"));
        }
        if !out.iter().any(|x: &String| x == trimmed) {
            if out.len() >= max_items {
                return Err(format!("列表项数量不能超过 {max_items}"));
            }
            out.push(trimmed.to_owned());
        }
    }
    Ok(out)
}

pub fn parse_csv_voices(raw: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let voice = part.trim();
        if voice.is_empty() {
            continue;
        }
        if voice.len() > 128
            || voice.chars().any(char::is_control)
            || voice.contains("..")
            || voice.contains("://")
        {
            return Err(format!("音色编号 \"{voice}\" 无效"));
        }
        if !out.iter().any(|x: &String| x == voice) {
            if out.len() >= 1000 {
                return Err("音色数量不能超过 1000".into());
            }
            out.push(voice.to_owned());
        }
    }
    Ok(out)
}

pub fn parse_csv_durations(raw: &str) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        let sec: u32 = t
            .parse()
            .map_err(|_| format!("时长 \"{t}\" 需为 1 至 600 的整数秒"))?;
        if !(1..=600).contains(&sec) {
            return Err(format!("时长 {sec}s 需在 1 至 600 秒之间"));
        }
        if !out.contains(&sec) {
            out.push(sec);
        }
    }
    Ok(out)
}

pub fn validate_new_model_input(
    raw_id: &str,
    raw_label: &str,
    existing_ids: &[&str],
) -> Result<(String, String), String> {
    let id = raw_id.trim();
    if id.is_empty() {
        return Err("请输入模型 ID".into());
    }
    if id.len() > 256 || id.chars().any(char::is_control) {
        return Err("模型 ID 无效或超过 256 字节".into());
    }
    if existing_ids.iter().any(|existing| *existing == id) {
        return Err(format!("模型 \"{id}\" 已存在，请直接编辑现有条目"));
    }
    let label = raw_label.trim();
    if label.chars().count() > 80 || label.chars().any(char::is_control) {
        return Err("模型显示名称不能超过 80 个字符".into());
    }
    Ok((id.to_owned(), label.to_owned()))
}

pub fn format_csv_strings(items: &[String]) -> String {
    items.join(", ")
}

pub fn format_csv_u32(items: &[u32]) -> String {
    items
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
