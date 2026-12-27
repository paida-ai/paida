//! The operator can repair an incompatible tuple without changing the proposal,
//! its ordered references, or a neighbouring setting on their behalf.
use super::{Catalogue, Dialog, Kind, MediaConstraints, MediaTuple, render, shot_ui};
use paida_core::director::GenerationParameters;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Parameter {
    Ratio,
    Resolution,
    Seconds,
    Audio,
}

impl Parameter {
    pub fn key(self) -> &'static str {
        match self {
            Self::Ratio => "ratio",
            Self::Resolution => "resolution",
            Self::Seconds => "seconds",
            Self::Audio => "audio",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Ratio => "画幅",
            Self::Resolution => "分辨率",
            Self::Seconds => "时长",
            Self::Audio => "声音",
        }
    }

    pub fn value(self, tuple: &MediaTuple) -> String {
        match self {
            Self::Ratio => tuple.aspect_ratio.clone(),
            Self::Resolution => tuple.resolution.clone(),
            Self::Seconds => tuple.seconds.map(|s| s.to_string()),
            Self::Audio => tuple.generate_audio.map(|v| v.to_string()),
        }
        .unwrap_or_default()
    }

    pub fn label(self, value: &str) -> String {
        match (self, value) {
            (_, "") => "服务默认".into(),
            (Self::Seconds, _) => format!("{value} 秒"),
            (Self::Audio, "true") => "有声".into(),
            (Self::Audio, _) => "静音".into(),
            _ => value.into(),
        }
    }

    pub fn set(self, tuple: &mut MediaTuple, value: &str) -> bool {
        if self.value(tuple) == value {
            return false;
        }
        match self {
            Self::Ratio => tuple.aspect_ratio = (!value.is_empty()).then(|| value.to_owned()),
            Self::Resolution => tuple.resolution = (!value.is_empty()).then(|| value.to_owned()),
            Self::Seconds => tuple.seconds = value.parse().ok(),
            Self::Audio => tuple.generate_audio = value.parse().ok(),
        }
        true
    }

    pub fn choices(self, dialog: &Dialog) -> Vec<(String, String)> {
        let tuple = &dialog.parameters;
        let mut choices = vec![(String::new(), self.label(""))];
        let Some(options) = dialog.constraints.as_ref() else {
            return choices;
        };
        let legal = match self {
            Self::Ratio => {
                options
                    .legal_ratios(tuple.seconds, tuple.resolution.as_deref())
                    .0
            }
            Self::Resolution => options.legal_resolutions(tuple.seconds),
            Self::Seconds => options
                .legal_durations()
                .into_iter()
                .map(|s| s.to_string())
                .collect(),
            Self::Audio if options.supports_audio_toggle => vec!["true".into(), "false".into()],
            Self::Audio => Vec::new(),
        };
        for id in legal {
            let label = self.label(&id);
            choices.push((id, label));
        }
        choices
    }
}

impl Dialog {
    pub(super) fn sync_constraints(&mut self, services: &Catalogue) {
        self.constraints = None;
        let kind = if self.preview.kind == "video" {
            Kind::Video
        } else {
            Kind::Image
        };
        let Ok(cap) = render::capability_for_request(
            services,
            self.service.as_deref(),
            self.model.as_deref(),
            kind,
            self.preview.reference_ids.len(),
            self.preview.video_reference_ids.len(),
            self.preview.audio_reference_ids.len(),
            self.preview.video_mode,
        ) else {
            return;
        };
        let Ok(profile) = services.resolve(cap, self.service.as_deref()) else {
            return;
        };
        self.service = Some(profile.id.clone());
        let Ok(model) = profile.select_model(cap, self.model.as_deref()) else {
            return;
        };
        if !profile.models.is_empty() {
            self.model = Some(model.id.clone());
        }
        if shot_ui::typed(profile, &model.id) {
            return;
        }
        let limits = self.limits.ensure(profile, &model.id, cap);
        self.constraints = Some(MediaConstraints::build(profile, &model, cap, Some(limits)));
    }

    pub(super) fn parameter_override(&self) -> Option<GenerationParameters> {
        (self.parameters != self.original || self.seed.is_some()).then(|| self.shot_values())
    }

    pub(super) fn conflict(&self) -> Option<String> {
        let limits = self.constraints.as_ref()?;
        if let Some(err) = &limits.dynamic_error {
            return Some(crate::studio::tasks::sanitize_text(err));
        }
        if self.parameters.generate_audio.is_some() && !limits.supports_audio_toggle {
            return Some("当前模型不支持切换声音，请把声音改为服务默认或换用其他模型。".into());
        }
        if !limits.is_valid_tuple(&self.parameters) {
            return Some(
                "该模型不支持当前参数组合。请选择可用的画幅、分辨率或时长，或恢复服务默认。".into(),
            );
        }
        let max = limits.max_inputs_for(
            self.parameters.aspect_ratio.as_deref(),
            self.parameters.resolution.as_deref(),
        );
        if self.preview.reference_ids.len() > max {
            return Some(format!(
                "当前设置最多支持 {max} 张参考图，请换用兼容的参数或模型。"
            ));
        }
        None
    }
}

impl Dialog {
    pub(super) fn shot_context<'a>(
        &'a self,
        services: &'a Catalogue,
    ) -> Option<(
        &'a paida_generation::Profile,
        &'a str,
        paida_generation::Capability,
    )> {
        let model = self.model.as_deref()?;
        let kind = if self.preview.kind == "video" {
            Kind::Video
        } else {
            Kind::Image
        };
        let cap = render::capability_for_request(
            services,
            self.service.as_deref(),
            Some(model),
            kind,
            self.preview.reference_ids.len(),
            self.preview.video_reference_ids.len(),
            self.preview.audio_reference_ids.len(),
            self.preview.video_mode,
        )
        .ok()?;
        let profile = services.resolve(cap, self.service.as_deref()).ok()?;
        shot_ui::typed(profile, model).then_some((profile, model, cap))
    }

    pub(super) fn counts(&self) -> shot_ui::Counts {
        shot_ui::Counts {
            images: self.preview.reference_ids.len(),
            videos: self.preview.video_reference_ids.len(),
            audios: self.preview.audio_reference_ids.len(),
        }
    }

    pub(super) fn shot_values(&self) -> shot_ui::ShotParameters {
        shot_ui::parameters(self.parameters.clone(), self.seed)
    }
}
