//! Self-drawn 24×24 vector logos for built-in external model providers.
//! All fills and strokes use adaptive Day/Night semantic swatches in `ui/tokens`.
use crate::{
    paint::c,
    tokens::{PANEL, providers},
};
use rune::{El, LineCap, Shape, canvas};

/// Known built-in provider brands with dedicated vector marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProviderBrand {
    OpenAi,
    Anthropic,
    DeepSeek,
    BigModel,
    Ark,
    OpenRouter,
    Gemini,
    Ollama,
    NewApi,
    Fal,
    WaveSpeed,
    Runway,
    ComfyUi,
    Tela,
}

impl ProviderBrand {
    pub const ALL: [Self; 14] = [
        Self::OpenAi,
        Self::Anthropic,
        Self::DeepSeek,
        Self::BigModel,
        Self::Ark,
        Self::OpenRouter,
        Self::Gemini,
        Self::Ollama,
        Self::NewApi,
        Self::Fal,
        Self::WaveSpeed,
        Self::Runway,
        Self::ComfyUi,
        Self::Tela,
    ];

    /// Maps a built-in chat or media preset identifier to its brand mark.
    pub fn from_preset_id(preset_id: &str) -> Option<Self> {
        match preset_id.trim().to_ascii_lowercase().as_str() {
            "openai-chat" | "openai" => Some(Self::OpenAi),
            "anthropic-chat" | "anthropic" => Some(Self::Anthropic),
            "deepseek-chat" | "deepseek" => Some(Self::DeepSeek),
            "bigmodel-chat" | "bigmodel" => Some(Self::BigModel),
            "ark-chat" | "ark" => Some(Self::Ark),
            "openrouter-chat" | "openrouter" => Some(Self::OpenRouter),
            "gemini-chat" | "gemini" => Some(Self::Gemini),
            "ollama-chat" | "ollama" => Some(Self::Ollama),
            "new-api" => Some(Self::NewApi),
            "fal" => Some(Self::Fal),
            "wavespeed" => Some(Self::WaveSpeed),
            "runway" => Some(Self::Runway),
            "comfyui" => Some(Self::ComfyUi),
            "tela" => Some(Self::Tela),
            _ => None,
        }
    }

    /// Resolves a provider brand from `preset_id` first, then `base_url` host/port or display name.
    pub fn resolve(preset_id: Option<&str>, base_url: &str, name: &str) -> Option<Self> {
        if let Some(brand) = preset_id.and_then(Self::from_preset_id) {
            return Some(brand);
        }
        let url = base_url.trim().to_ascii_lowercase();
        let lower_name = name.trim().to_ascii_lowercase();

        if url.contains("api.openai.com") || lower_name.contains("openai") {
            return Some(Self::OpenAi);
        }
        if url.contains("anthropic.com")
            || lower_name.contains("anthropic")
            || lower_name.contains("claude")
        {
            return Some(Self::Anthropic);
        }
        if url.contains("deepseek.com") || lower_name.contains("deepseek") {
            return Some(Self::DeepSeek);
        }
        if url.contains("bigmodel.cn")
            || url.contains("zhipu")
            || lower_name.contains("bigmodel")
            || name.contains("智谱")
            || lower_name.contains("glm")
        {
            return Some(Self::BigModel);
        }
        if url.contains("volces.com")
            || url.contains("volcengine")
            || name.contains("火山")
            || name.contains("方舟")
            || lower_name.contains("volc")
        {
            return Some(Self::Ark);
        }
        if url.contains("openrouter.ai") || lower_name.contains("openrouter") {
            return Some(Self::OpenRouter);
        }
        if url.contains("generativelanguage.googleapis.com") || lower_name.contains("gemini") {
            return Some(Self::Gemini);
        }
        if url.contains(":11434") || lower_name.contains("ollama") {
            return Some(Self::Ollama);
        }
        if lower_name.contains("new api")
            || lower_name.contains("new-api")
            || lower_name.contains("newapi")
        {
            return Some(Self::NewApi);
        }
        if url.contains("fal.run")
            || url.contains("fal.ai")
            || lower_name == "fal"
            || lower_name.starts_with("fal ")
        {
            return Some(Self::Fal);
        }
        if url.contains("wavespeed.ai") || lower_name.contains("wavespeed") {
            return Some(Self::WaveSpeed);
        }
        if url.contains("runwayml.com") || lower_name.contains("runway") {
            return Some(Self::Runway);
        }
        if url.contains(":8188") || lower_name.contains("comfy") {
            return Some(Self::ComfyUi);
        }
        if url.contains(":8765") || lower_name.contains("tela") {
            return Some(Self::Tela);
        }
        None
    }

    /// Infers a vendor brand mark directly from a model ID / display name when
    /// the model is accessed through an aggregator or router service.
    pub fn from_model_id(model: &str) -> Option<Self> {
        let m = model.trim().to_ascii_lowercase();
        if m.is_empty() {
            return None;
        }
        if m.contains("deepseek") {
            return Some(Self::DeepSeek);
        }
        if m.contains("claude") || m.contains("anthropic") {
            return Some(Self::Anthropic);
        }
        if m.contains("glm")
            || m.contains("cogview")
            || m.contains("cogvideo")
            || m.contains("zhipu")
        {
            return Some(Self::BigModel);
        }
        if m.contains("gpt-")
            || m.starts_with("gpt")
            || m.contains("/gpt")
            || m.contains("dall-e")
            || m.contains("sora")
            || m.starts_with("o1")
            || m.starts_with("o3")
            || m.starts_with("o4")
        {
            return Some(Self::OpenAi);
        }
        if m.contains("gemini") || m.contains("imagen") || m.contains("veo") {
            return Some(Self::Gemini);
        }
        if m.contains("doubao")
            || m.contains("seedream")
            || m.contains("seedance")
            || m.contains("jimeng")
        {
            return Some(Self::Ark);
        }
        if m.contains("runway") || m.contains("gen-3") || m.contains("gen-4") {
            return Some(Self::Runway);
        }
        None
    }
}

/// Renders a crisp 24×24 vector logo for a built-in provider brand.
pub fn logo(brand: ProviderBrand, size: f32) -> El {
    let shape = match brand {
        ProviderBrand::OpenAi => Shape::new().stroke_svg(
            "M9.40 13.50L9.40 7.00A3.75 3.75 0 0 1 16.89 6.75\
             M9.40 10.50L15.03 7.25A3.75 3.75 0 0 1 19.00 13.61\
             M12.00 9.00L17.63 12.25A3.75 3.75 0 0 1 14.10 18.86\
             M14.60 10.50L14.60 17.00A3.75 3.75 0 0 1 7.11 17.25\
             M14.60 13.50L8.97 16.75A3.75 3.75 0 0 1 5.00 10.39\
             M12.00 15.00L6.37 11.75A3.75 3.75 0 0 1 9.90 5.14",
            1.65,
            LineCap::Round,
            c(providers::OPENAI),
        ),
        ProviderBrand::Anthropic => Shape::new()
            .fill_svg("M7.3 4.8H10.1L5.0 19.2H2.2Z", c(providers::ANTHROPIC))
            .fill_svg("M7.9 4.8H10.7L15.8 19.2H13.0Z", c(providers::ANTHROPIC))
            .fill_svg("M5.6 13.5H12.3L13.0 15.8H4.9Z", c(providers::ANTHROPIC))
            .fill_svg("M13.6 4.8H16.5L21.6 19.2H18.7Z", c(providers::ANTHROPIC)),
        ProviderBrand::DeepSeek => Shape::new()
            .fill_svg(
                "M15.8 8.9C15.1 7.0 15.8 5.0 16.9 4.3C17.4 5.9 18.7 6.8 20.6 6.7\
                 C21.6 6.6 22.3 6.2 22.6 5.9C22.4 7.8 21.0 9.5 19.4 10.1\
                 C19.3 13.6 17.8 17.0 14.8 18.6C16.2 18.9 17.6 18.8 18.5 19.5\
                 C17.1 20.4 14.6 20.1 13.1 19.4C10.9 20.4 7.7 20.3 5.2 18.6\
                 C2.2 16.6 1.5 12.2 3.3 8.8C5.1 5.4 9.0 4.6 12.4 5.8\
                 C13.0 5.1 13.8 4.8 14.2 4.8C13.7 5.7 13.7 6.6 14.2 7.3\
                 C14.8 7.8 15.4 8.3 15.8 8.9Z",
                c(providers::DEEPSEEK),
            )
            .fill_svg(
                "M4.6 10.6C5.0 14.2 7.6 16.8 10.6 17.5C9.5 15.8 9.9 14.2 11.4 14.6\
                 C11.9 15.9 12.9 16.9 14.1 17.2C11.1 14.4 9.3 10.9 4.6 10.6Z",
                c(PANEL),
            )
            .fill_svg(
                "M13.6 10.3C14.7 10.4 15.6 11.6 15.3 12.7C14.4 13.0 13.4 12.3 13.3 11.3\
                 C13.2 10.8 13.3 10.4 13.6 10.3Z",
                c(PANEL),
            )
            .fill_svg(
                "M14.3 11.3A0.65 0.65 0 1 1 13.0 11.3A0.65 0.65 0 1 1 14.3 11.3Z",
                c(providers::DEEPSEEK),
            ),
        ProviderBrand::BigModel => Shape::new()
            .fill_svg(
                "M21.8 6.4V12.0H20.2C20.2 12.0 17.1 12.2 14.6 9.6\
                 C12.0 6.9 12.0 3.3 12.0 3.3V1.5L21.8 6.4Z",
                c(providers::BIGMODEL_DEEP),
            )
            .fill_svg(
                "M2.2 6.4V12.0H3.8C3.8 12.0 6.9 12.2 9.4 9.6\
                 C12.0 6.9 12.0 3.3 12.0 3.3V1.5L2.2 6.4Z",
                c(providers::BIGMODEL_LIGHT),
            )
            .fill_svg(
                "M2.2 17.6V12.0H3.8C3.8 12.0 6.9 11.8 9.4 14.4\
                 C12.0 17.1 12.0 20.7 12.0 20.7V22.5L2.2 17.6Z",
                c(providers::BIGMODEL_DEEP),
            )
            .fill_svg(
                "M21.8 17.6V12.0H20.2C20.2 12.0 17.1 11.8 14.6 14.4\
                 C12.0 17.1 12.0 20.7 12.0 20.7V22.5L21.8 17.6Z",
                c(providers::BIGMODEL_LIGHT),
            ),
        ProviderBrand::Ark => Shape::new()
            .fill_svg("M4.8 20.4L8.6 7.4L12.4 20.4Z", c(providers::ARK_BLUE))
            .fill_svg("M9.8 20.4L14.2 3.6L18.8 20.4Z", c(providers::ARK_BLUE))
            .fill_svg("M2.4 20.4L5.0 13.8L7.6 20.4Z", c(providers::ARK_CYAN))
            .fill_svg("M7.6 20.4L11.2 9.8L14.8 20.4Z", c(providers::ARK_CYAN))
            .fill_svg("M16.2 20.4L18.9 11.8L21.6 20.4Z", c(providers::ARK_CYAN)),
        ProviderBrand::OpenRouter => Shape::new()
            .stroke_svg(
                "M3.6 12.0H7.8C10.0 12.0 11.0 7.0 13.8 7.0H19.4\
                 M7.8 12.0C10.0 12.0 11.0 17.0 13.8 17.0H19.4\
                 M16.4 4.2L19.6 7.0L16.4 9.8\
                 M16.4 14.2L19.6 17.0L16.4 19.8",
                2.1,
                LineCap::Round,
                c(providers::OPENROUTER),
            ),
        ProviderBrand::Gemini => Shape::new()
            .fill_svg(
                "M12.0 2.0C12.8 7.7 16.3 11.2 22.0 12.0\
                 C16.3 12.8 12.8 16.3 12.0 22.0\
                 C11.2 16.3 7.7 12.8 2.0 12.0\
                 C7.7 11.2 11.2 7.7 12.0 2.0Z",
                c(providers::GEMINI_BLUE),
            )
            .fill_svg(
                "M12.0 2.0C11.2 7.7 7.7 11.2 2.0 12.0\
                 C7.7 12.8 11.2 16.3 12.0 22.0Z",
                c(providers::GEMINI_VIOLET),
            ),
        ProviderBrand::Ollama => Shape::new()
            .stroke_svg(
                "M8.0 10.0V5.2C8.0 3.7 10.2 3.7 10.2 5.2V8.6\
                 M13.8 8.6V5.2C13.8 3.7 16.0 3.7 16.0 5.2V10.0\
                 M10.2 8.6C11.3 8.2 12.7 8.2 13.8 8.6\
                 M8.0 10.0C6.1 11.1 5.6 13.6 6.4 16.4C7.0 18.6 8.3 20.2 8.3 21.0\
                 M16.0 10.0C17.9 11.1 18.4 13.6 17.6 16.4C17.0 18.6 15.7 20.2 15.7 21.0\
                 M9.8 16.2Q12.0 17.8 14.2 16.2",
                1.75,
                LineCap::Round,
                c(providers::OLLAMA),
            )
            .fill_svg(
                "M10.4 13.1A1.0 1.0 0 1 1 8.4 13.1A1.0 1.0 0 1 1 10.4 13.1Z\
                 M15.6 13.1A1.0 1.0 0 1 1 13.6 13.1A1.0 1.0 0 1 1 15.6 13.1Z",
                c(providers::OLLAMA),
            ),
        ProviderBrand::NewApi => Shape::new()
            .stroke_svg(
                "M12.0 2.6L20.1 7.3V16.7L12.0 21.4L3.9 16.7V7.3Z",
                1.85,
                LineCap::Round,
                c(providers::NEWAPI_TEAL),
            )
            .stroke_svg(
                "M8.6 15.8V8.2L15.4 15.8V8.2",
                2.0,
                LineCap::Round,
                c(providers::NEWAPI_MINT),
            ),
        ProviderBrand::Fal => Shape::new()
            .fill_svg(
                "M5.0 5.0H10.5C10.5 8.1 8.1 10.5 5.0 10.5Z\
                 M19.0 5.0H13.5C13.5 8.1 15.9 10.5 19.0 10.5Z\
                 M5.0 19.0H10.5C10.5 15.9 8.1 13.5 5.0 13.5Z\
                 M19.0 19.0H13.5C13.5 15.9 15.9 13.5 19.0 13.5Z",
                c(providers::FAL),
            )
            .stroke_svg(
                "M16.2 12.0A4.2 4.2 0 1 1 7.8 12.0A4.2 4.2 0 1 1 16.2 12.0Z",
                2.2,
                LineCap::Round,
                c(providers::FAL),
            ),
        ProviderBrand::WaveSpeed => Shape::new()
            .stroke_svg(
                "M2.6 14.5Q5.2 7.5 8.0 13.5Q10.8 19.5 13.8 11.2Q16.2 4.8 19.2 11.2Q20.4 13.8 21.6 11.5",
                2.2,
                LineCap::Round,
                c(providers::WAVESPEED_BLUE),
            )
            .stroke_svg(
                "M4.0 18.0Q7.4 13.4 10.8 17.2Q14.0 20.6 17.4 15.0Q19.2 12.2 21.4 14.8",
                1.7,
                LineCap::Round,
                c(providers::WAVESPEED_CYAN),
            ),
        ProviderBrand::Runway => Shape::new()
            .stroke_svg(
                "M6.0 19.2V4.8H13.4C16.5 4.8 18.2 6.4 18.2 8.9C18.2 11.4 16.5 13.0 13.4 13.0H6.0\
                 M12.6 13.0L18.4 19.2",
                2.5,
                LineCap::Round,
                c(providers::RUNWAY),
            ),
        ProviderBrand::ComfyUi => Shape::new()
            .stroke_svg(
                "M8.6 7.5C12.2 7.5 11.8 12.0 15.4 12.0\
                 M8.6 16.5C12.2 16.5 11.8 12.0 15.4 12.0",
                1.8,
                LineCap::Round,
                c(providers::COMFY_BLUE),
            )
            .fill_svg(
                "M3.0 5.0H8.6Q9.6 5.0 9.6 6.0V9.0Q9.6 10.0 8.6 10.0H3.0Q2.0 10.0 2.0 9.0V6.0Q2.0 5.0 3.0 5.0Z\
                 M3.0 14.0H8.6Q9.6 14.0 9.6 15.0V18.0Q9.6 19.0 8.6 19.0H3.0Q2.0 19.0 2.0 18.0V15.0Q2.0 14.0 3.0 14.0Z",
                c(providers::COMFY_BLUE),
            )
            .fill_svg(
                "M15.4 9.0H21.0Q22.0 9.0 22.0 10.0V14.0Q22.0 15.0 21.0 15.0H15.4Q14.4 15.0 14.4 14.0V10.0Q14.4 9.0 15.4 9.0Z",
                c(providers::COMFY_AMBER),
            ),
        ProviderBrand::Tela => Shape::new()
            .fill_svg("M12.0 2.8L20.2 7.4L12.0 12.0L3.8 7.4Z", c(providers::TELA_SKY))
            .fill_svg("M3.8 8.4L11.4 12.7V21.2L3.8 16.8Z", c(providers::TELA_TEAL))
            .fill_svg(
                "M20.2 8.4L12.6 12.7V21.2L20.2 16.8Z",
                c(providers::TELA_TEAL).alpha(0.75),
            ),
    };
    canvas(shape.view_box(24., 24.)).size(size, size)
}
