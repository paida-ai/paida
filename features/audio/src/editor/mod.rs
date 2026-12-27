//! Compact audio generation editor state machine.
//! Reuses only compatible audio catalog metadata, displays unknown cost
//! explicitly when absent, supports non-network `"audio_plan"` preview, and
//! sends the current settings on Generate without a second prompt.
use crate::{
    AudioCapabilityKind, AudioCatalogModel, AudioCatalogProvider, AudioHost, AudioRequest,
};
use rune::{Key, KeyEvent, TextEdit, Tx};

mod view;
pub use view::editor_view;

pub(super) const DEFAULT_MAX_SECONDS: u32 = 600;
pub(super) const MIN_SECONDS: u32 = 1;
pub(super) const MAX_PROMPT_BYTES: usize = 32_768;

/// Normalized summary returned by a real `"audio_plan"` host operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioPlanSummary {
    pub service_label: String,
    pub model_label: String,
    pub limits_note: Option<String>,
    pub voices_note: Option<String>,
    pub cost_label: String,
    pub raw_preview: String,
}

/// Interactive audio generation draft stored on the window while the dialog is open.
pub struct AudioGenDraft {
    pub node_id: u64,
    pub revision: u64,
    pub capability: AudioCapabilityKind,
    pub service_id: Option<String>,
    pub model_id: Option<String>,
    pub voice: Option<String>,
    pub custom_voice: TextEdit,
    pub seconds: Option<u32>,
    pub prompt: TextEdit,
    pub request_id: String,
    pub preview: Option<AudioPlanSummary>,
    pub preview_dirty: bool,
    pub error: Option<String>,
}

impl AudioGenDraft {
    pub fn new(
        node_id: u64,
        revision: u64,
        initial_prompt: &str,
        initial_cap: AudioCapabilityKind,
        request_id: String,
        catalog: &[AudioCatalogProvider],
    ) -> Self {
        let mut draft = Self {
            node_id,
            revision,
            capability: initial_cap,
            service_id: None,
            model_id: None,
            voice: None,
            custom_voice: TextEdit::new(""),
            seconds: None,
            prompt: TextEdit::new(initial_prompt).with_return_inserts_newline(true),
            request_id,
            preview: None,
            preview_dirty: true,
            error: None,
        };
        draft.reconcile(catalog);
        draft
    }

    pub fn set_capability(&mut self, cap: AudioCapabilityKind, catalog: &[AudioCatalogProvider]) {
        if self.capability == cap {
            return;
        }
        self.capability = cap;
        self.service_id = None;
        self.model_id = None;
        self.voice = None;
        self.custom_voice = TextEdit::new("");
        self.seconds = None;
        self.mark_dirty();
        self.reconcile(catalog);
    }

    pub fn select_service(&mut self, service_id: String, catalog: &[AudioCatalogProvider]) {
        if self.service_id.as_deref() == Some(service_id.as_str()) {
            return;
        }
        self.service_id = Some(service_id);
        self.model_id = None;
        self.voice = None;
        self.custom_voice = TextEdit::new("");
        self.seconds = None;
        self.mark_dirty();
        self.reconcile(catalog);
    }

    pub fn select_model(&mut self, model_id: String, catalog: &[AudioCatalogProvider]) {
        if self.model_id.as_deref() == Some(model_id.as_str()) {
            return;
        }
        self.model_id = Some(model_id);
        self.voice = None;
        self.seconds = None;
        self.mark_dirty();
        self.reconcile(catalog);
    }

    pub fn set_voice(&mut self, voice: Option<String>) {
        self.voice = voice;
        self.mark_dirty();
    }

    pub fn set_seconds(&mut self, seconds: Option<u32>) {
        self.seconds = seconds.map(|s| s.clamp(MIN_SECONDS, DEFAULT_MAX_SECONDS));
        self.mark_dirty();
    }

    pub fn step_seconds(&mut self, delta: i32) {
        let base = self.seconds.unwrap_or(5) as i32;
        let next = (base + delta).clamp(MIN_SECONDS as i32, DEFAULT_MAX_SECONDS as i32) as u32;
        self.seconds = Some(next);
        self.mark_dirty();
    }

    pub fn mark_dirty(&mut self) {
        self.preview_dirty = true;
        self.error = None;
    }

    pub fn apply_plan(&mut self, summary: AudioPlanSummary) {
        self.preview = Some(summary);
        self.preview_dirty = false;
        self.error = None;
    }

    pub fn apply_error(&mut self, message: String) {
        self.error = Some(message);
    }

    /// Reconciles service, model, voice, and duration strictly against
    /// compatible catalog entries so invalid parameters are never retained.
    pub fn reconcile(&mut self, catalog: &[AudioCatalogProvider]) {
        let compatible: Vec<&AudioCatalogProvider> = catalog
            .iter()
            .filter(|p| p.supports(self.capability))
            .collect();
        let active_provider = self
            .service_id
            .as_deref()
            .and_then(|id| compatible.iter().copied().find(|p| p.id == id))
            .or_else(|| compatible.first().copied());
        let Some(provider) = active_provider else {
            self.service_id = None;
            self.model_id = None;
            self.voice = None;
            self.seconds = None;
            return;
        };
        self.service_id = Some(provider.id.clone());

        let models = provider.models_for(self.capability);
        let active_model = self
            .model_id
            .as_deref()
            .and_then(|id| models.iter().copied().find(|m| m.id == id))
            .or_else(|| models.first().copied());
        let Some(model) = active_model else {
            self.model_id = None;
            self.voice = None;
            self.seconds = None;
            return;
        };
        self.model_id = Some(model.id.clone());

        if self.capability.uses_voice() {
            self.seconds = None;
            if !model.voices.is_empty() {
                if !self
                    .voice
                    .as_deref()
                    .is_some_and(|v| model.voices.iter().any(|k| k == v))
                {
                    self.voice = model.voices.first().cloned();
                }
            } else {
                self.voice = None;
            }
        } else {
            self.voice = None;
            if !model.durations.is_empty() {
                if !self.seconds.is_some_and(|s| model.durations.contains(&s)) {
                    self.seconds = model.durations.first().copied();
                }
            } else {
                self.seconds = self
                    .seconds
                    .map(|s| s.clamp(MIN_SECONDS, DEFAULT_MAX_SECONDS));
            }
        }
    }

    pub fn effective_voice(&self, model: Option<&AudioCatalogModel>) -> Option<String> {
        if !self.capability.uses_voice() {
            return None;
        }
        if model.is_some_and(|m| !m.voices.is_empty()) {
            self.voice.clone()
        } else {
            let trimmed = self.custom_voice.text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
    }

    pub fn validate(&self, catalog: &[AudioCatalogProvider]) -> Result<(), String> {
        if self.prompt.is_composing() || self.custom_voice.is_composing() {
            return Err("请先完成输入".into());
        }
        let prompt = self.prompt.text.trim();
        if prompt.is_empty() {
            return Err("请输入音频描述或台词".into());
        }
        if self.prompt.text.len() > MAX_PROMPT_BYTES {
            return Err("音频描述过长，请精简后再试".into());
        }
        let Some(provider) = catalog.iter().find(|p| {
            self.service_id.as_deref() == Some(p.id.as_str()) && p.supports(self.capability)
        }) else {
            return Err(format!(
                "请先配置支持「{}」的音频服务",
                self.capability.label()
            ));
        };
        let Some(model) = provider
            .models_for(self.capability)
            .into_iter()
            .find(|m| self.model_id.as_deref() == Some(m.id.as_str()))
        else {
            return Err("当前服务没有可用于此功能的模型".into());
        };
        if let Some(voice) = self.effective_voice(Some(model)) {
            if voice.len() > 128
                || voice.chars().any(char::is_control)
                || voice.contains("..")
                || voice.contains("://")
            {
                return Err("音色名称格式不正确，请检查后重试".into());
            }
            if !model.voices.is_empty() && !model.voices.iter().any(|k| k == &voice) {
                return Err(format!("当前模型不支持音色「{voice}」"));
            }
        }
        if let Some(sec) = self.seconds
            && !model.durations.is_empty()
            && !model.durations.contains(&sec)
        {
            return Err(format!("当前模型不支持 {sec} 秒时长"));
        }
        Ok(())
    }

    /// Same local validation for the canvas button and the optional editor.
    pub fn generation_request(
        &self,
        catalog: &[AudioCatalogProvider],
    ) -> Result<AudioRequest, String> {
        self.validate(catalog)?;
        self.build_request(true)
            .ok_or_else(|| "请输入有效的音频描述或台词".into())
    }

    pub fn build_request(&self, confirm: bool) -> Option<AudioRequest> {
        let prompt = self.prompt.text.trim();
        if prompt.is_empty() || prompt.len() > MAX_PROMPT_BYTES {
            return None;
        }
        let voice = if self.capability.uses_voice() {
            self.voice
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .or_else(|| {
                    let custom = self.custom_voice.text.trim();
                    (!custom.is_empty()).then_some(custom)
                })
                .map(str::to_owned)
        } else {
            None
        };
        let seconds = if self.capability.uses_duration() {
            self.seconds
        } else {
            None
        };
        Some(AudioRequest {
            node_id: self.node_id,
            prompt: prompt.to_owned(),
            service: self.service_id.clone(),
            model: self.model_id.clone(),
            capability: self.capability,
            voice,
            seconds,
            request_id: (!self.request_id.trim().is_empty()).then(|| self.request_id.clone()),
            confirm,
        })
    }
}

/// Handles keyboard events while the compact audio generation dialog is open.
/// Never submits a paid generation request on Escape or accidental text Enter.
pub fn editor_key(host: &mut dyn AudioHost, event: &KeyEvent, tx: &mut Tx) -> bool {
    if host.audio_draft().is_none() {
        return false;
    }
    if event.key == Key::Escape {
        host.close_audio_draft();
        tx.instant();
        return true;
    }
    matches!(
        tx.focused(),
        Some("audio-gen-prompt" | "audio-gen-voice-input")
    )
    .then_some(false)
    .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_catalog() -> Vec<AudioCatalogProvider> {
        vec![AudioCatalogProvider {
            id: "svc-a".into(),
            name: "测试音频服务".into(),
            driver_label: "自定义".into(),
            models: vec![
                AudioCatalogModel {
                    id: "tts-1".into(),
                    label: "语音模型".into(),
                    capabilities: vec![AudioCapabilityKind::Speech],
                    voices: vec!["nova".into(), "echo".into()],
                    durations: vec![],
                },
                AudioCatalogModel {
                    id: "bgm-1".into(),
                    label: "音乐模型".into(),
                    capabilities: vec![
                        AudioCapabilityKind::Music,
                        AudioCapabilityKind::SoundEffect,
                    ],
                    voices: vec![],
                    durations: vec![10, 30],
                },
            ],
        }]
    }

    #[test]
    fn direct_generation_uses_the_current_audio_settings_without_a_quote() {
        let catalog = sample_catalog();
        let mut draft = AudioGenDraft::new(
            7,
            2,
            "  车到了  ",
            AudioCapabilityKind::Speech,
            String::new(),
            &catalog,
        );
        draft.set_voice(Some("echo".into()));
        let req = draft.generation_request(&catalog).unwrap();
        assert!(req.confirm && req.request_id.is_none());
        assert_eq!(req.voice.as_deref(), Some("echo"));
        assert_eq!(req.prompt, "车到了");
        assert!(req.seconds.is_none() && draft.preview.is_none());

        draft.set_capability(AudioCapabilityKind::SoundEffect, &catalog);
        draft.set_seconds(Some(30));
        let req = draft.generation_request(&catalog).unwrap();
        assert_eq!(req.model.as_deref(), Some("bgm-1"));
        assert_eq!(req.seconds, Some(30));
        assert!(req.voice.is_none());
        draft.set_seconds(Some(9));
        assert!(draft.generation_request(&catalog).is_err());
        draft.prompt = TextEdit::new("");
        assert!(draft.generation_request(&catalog).is_err());
    }

    #[test]
    fn switching_capability_filters_models_and_clears_incompatible_params() {
        let cat = sample_catalog();
        let mut draft = AudioGenDraft::new(
            1,
            4,
            "傍晚的风声",
            AudioCapabilityKind::Speech,
            "req-1".into(),
            &cat,
        );
        assert_eq!(draft.model_id.as_deref(), Some("tts-1"));
        assert_eq!(draft.voice.as_deref(), Some("nova"));
        assert_eq!(draft.seconds, None);

        draft.apply_plan(AudioPlanSummary {
            service_label: "测试音频服务".into(),
            model_label: "语音模型".into(),
            limits_note: None,
            voices_note: None,
            cost_label: "费用暂未提供报价".into(),
            raw_preview: "{}".into(),
        });
        assert!(!draft.preview_dirty);

        draft.set_capability(AudioCapabilityKind::Music, &cat);
        assert!(draft.preview_dirty);
        assert_eq!(draft.model_id.as_deref(), Some("bgm-1"));
        assert_eq!(draft.voice, None);
        assert_eq!(draft.seconds, Some(10));

        let req = draft.build_request(true).unwrap();
        assert_eq!(req.capability, AudioCapabilityKind::Music);
        assert_eq!(req.voice, None);
        assert_eq!(req.seconds, Some(10));
        assert!(req.confirm);
    }

    #[test]
    fn validation_rejects_empty_prompt_and_missing_service() {
        let cat = sample_catalog();
        let draft = AudioGenDraft::new(
            1,
            1,
            "   ",
            AudioCapabilityKind::Speech,
            "req-2".into(),
            &cat,
        );
        assert!(draft.validate(&cat).is_err());

        let no_svc = AudioGenDraft::new(
            1,
            1,
            "测试台词",
            AudioCapabilityKind::Speech,
            "req-3".into(),
            &[],
        );
        assert!(no_svc.validate(&[]).is_err());
        assert!(no_svc.build_request(false).is_some());
    }
}
