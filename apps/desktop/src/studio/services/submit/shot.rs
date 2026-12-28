//! A shot retains independent material lists when switching input modes.
//! No role is inferred by truncating references or promoting a dangling tail.
use super::*;
use crate::studio::{
    panel::NodePrefs,
    services::shot_ui::{self, ShotParameters},
};
use paida_generation::{CreationSpec, SlotKind};

#[derive(Default)]
pub(in crate::studio::services) struct Binding {
    pub seed: Option<u32>,
    pub videos: Vec<Id>,
    pub audios: Vec<Id>,
    pub choices: Vec<(Id, Kind)>,
    pub tail: Option<Id>,
    pub editor: bool,
    inactive: Option<render::AlternateShot>,
}

impl Binding {
    pub(super) fn new(
        s: &Studio,
        id: Id,
        prefs: Option<&NodePrefs>,
        mode: render::VideoMode,
    ) -> Self {
        let mut b = Self::default();
        if let Some(p) = prefs {
            b.seed = p.seed;
            b.inactive = p.alternate.clone();
            if mode == render::VideoMode::Reference {
                b.videos = p.video_reference_ids.clone();
                b.audios = p.audio_reference_ids.clone();
            } else if let (None, tail) =
                crate::studio::panel::composer::keyframes::resolve_keyframes(s, id)
            {
                b.tail = tail;
            }
        }
        for source in s.board.inputs(id) {
            let Some(n) = s.board.get(source) else {
                continue;
            };
            if (n.kind == Kind::Video && n.roll.main().is_some())
                || (n.kind == Kind::Audio && n.audio.is_some())
            {
                b.choices.push((source, n.kind));
            }
        }
        b
    }
}

impl Review {
    pub(in crate::studio::services) fn typed(&self, services: &Catalogue) -> bool {
        if let Some((service, model)) = self.selected.as_deref().zip(self.model.as_deref()) {
            return services
                .profiles()
                .iter()
                .any(|p| p.id == service && p.has_model_routes(model));
        }
        self.resolve_active(services)
            .is_ok_and(|(p, m)| p.has_model_routes(&m.id))
    }

    pub(in crate::studio::services) fn counts(&self) -> shot_ui::Counts {
        let anchors =
            usize::from(self.first_frame_id.is_some()) + usize::from(self.last_frame_id.is_some());
        shot_ui::Counts {
            images: self.uploads.len() + self.pack_asset_count + anchors,
            videos: self.binding.videos.len(),
            audios: self.binding.audios.len(),
        }
    }

    pub(in crate::studio::services) fn shot_values(&self) -> ShotParameters {
        let mut p = shot_ui::parameters(self.tuple(), self.binding.seed);
        p.anchor_strength = self.anchor_strength;
        p.motion_guidance = self.motion_guidance;
        p.negative_prompt = self.negative_prompt_opt();
        p.no_onscreen_text = self.no_onscreen_text;
        p.shot_scale = self.shot_scale.clone();
        p.performance_mode = self.performance_mode;
        p.lip_sync_window = self.lip_sync_window;
        p
    }

    pub(in crate::studio::services) fn set_shot_values(&mut self, v: ShotParameters) {
        self.binding.seed = v.seed;
        self.anchor_strength = v.anchor_strength;
        self.motion_guidance = v.motion_guidance;
        self.no_onscreen_text = v.no_onscreen_text;
        self.shot_scale = v.shot_scale.clone();
        self.performance_mode = v.performance_mode.filter(|m| !m.is_default());
        self.lip_sync_window = if self.performance_mode == Some(paida_generation::PerformanceMode::LipSync) {
            v.lip_sync_window
        } else {
            None
        };
        let next_start = self
            .lip_sync_window
            .map(|w| w.start_ms.to_string())
            .unwrap_or_default();
        let next_end = self
            .lip_sync_window
            .map(|w| w.end_ms.to_string())
            .unwrap_or_default();
        if self.lip_sync_start_edit.text != next_start {
            self.lip_sync_start_edit = TextEdit::new(&next_start);
        }
        if self.lip_sync_end_edit.text != next_end {
            self.lip_sync_end_edit = TextEdit::new(&next_end);
        }
        let next_neg = v.negative_prompt.as_deref().unwrap_or("");
        if self.negative_prompt.text != next_neg {
            self.negative_prompt = TextEdit::new(next_neg);
        }
        self.set_tuple(shot_ui::tuple(&v));
        self.error.clear();
        self.model_error = None;
        self.invalidate_plan();
    }

    pub(super) fn reconcile_spec(&mut self, p: &Profile, m: &str, cap: Capability) {
        if !p.supports_model_route(m, cap) {
            self.model_error = Some("模型不支持当前模式，请调整素材或选择其他模型".into());
        }
        self.count = 1;
    }

    pub(in crate::studio::services) fn spec(&self, services: &Catalogue) -> Option<CreationSpec> {
        let (p, m) = self.resolve_active(services).ok()?;
        self.counts().spec(p, &m.id, self.capability(services))
    }

    pub(in crate::studio::services) fn request_seed(&self, services: &Catalogue) -> Option<u32> {
        if !self.typed(services) {
            return Some(self.frozen_seed);
        }
        // The project service derives random seeds from the task. Remember
        // only an explicit retake seed, never a resolved model default.
        self.binding.seed
    }

    pub(super) fn switch_typed(&mut self, mode: render::VideoMode, services: &Catalogue) {
        let first_last = self.video_mode == render::VideoMode::FirstLastFrame;
        let shot = render::ShotSettings {
            video_mode: self.video_mode,
            service_id: self.selected.clone(),
            model_id: self.model.clone(),
            seed: self.binding.seed,
            aspect_ratio: self.aspect_ratio.clone(),
            resolution: self.resolution.clone(),
            seconds: self.seconds,
            generate_audio: self.generate_audio,
            count: self.count,
            image_reference_ids: Some(if first_last {
                Vec::new()
            } else {
                self.uploads.clone()
            }),
            video_reference_ids: std::mem::take(&mut self.binding.videos),
            audio_reference_ids: std::mem::take(&mut self.binding.audios),
            keyframes: if first_last {
                Some((
                    self.uploads.first().copied(),
                    self.uploads.get(1).copied().or(self.binding.tail),
                ))
            } else {
                (self.first_frame_id.is_some() || self.last_frame_id.is_some())
                    .then_some((self.first_frame_id, self.last_frame_id))
            },
            continuity_pack_id: self.continuity_pack_id,
            anchor_strength: self.anchor_strength,
            motion_guidance: self.motion_guidance,
            negative_prompt: self.negative_prompt_opt(),
            no_onscreen_text: self.no_onscreen_text,
            shot_scale: self.shot_scale.clone(),
            performance_mode: self.performance_mode,
            lip_sync_window: self.lip_sync_window,
            ..Default::default()
        };
        let old = render::AlternateShot {
            prompt: self.prompt.text.clone(),
            settings: Box::new(shot),
        };
        self.video_mode = mode;
        self.uploads.clear();
        self.binding.tail = None;
        self.first_frame_id = None;
        self.last_frame_id = None;
        if let Some(other) = self
            .binding
            .inactive
            .replace(old)
            .filter(|d| d.settings.video_mode == mode)
        {
            let p = *other.settings;
            if mode == render::VideoMode::FirstLastFrame {
                if let Some((Some(first), last)) = p.keyframes {
                    self.uploads.push(first);
                    self.uploads.extend(last);
                } else {
                    self.binding.tail = p.keyframes.and_then(|(_, last)| last);
                }
            } else {
                self.uploads = p.image_reference_ids.unwrap_or_default();
                self.binding.videos = p.video_reference_ids;
                self.binding.audios = p.audio_reference_ids;
                if let Some((a, b)) = p.keyframes {
                    self.first_frame_id = a;
                    self.last_frame_id = b;
                }
            }
            self.selected = p.service_id;
            self.model = p.model_id;
            self.continuity_pack_id = p.continuity_pack_id;
            self.prompt = crate::studio::panel::media_editor(&other.prompt);
            self.set_shot_values(ShotParameters {
                seed: p.seed,
                aspect_ratio: p.aspect_ratio,
                resolution: p.resolution,
                generate_audio: p.generate_audio,
                seconds: p.seconds,
                anchor_strength: p.anchor_strength,
                motion_guidance: p.motion_guidance,
                negative_prompt: p.negative_prompt,
                no_onscreen_text: p.no_onscreen_text,
                shot_scale: p.shot_scale,
                performance_mode: p.performance_mode,
                lip_sync_window: p.lip_sync_window,
            });
        } else {
            self.prompt = TextEdit::new("");
            self.set_shot_values(ShotParameters::default());
        }
        self.first = 0;
        self.reconcile_with(services, false);
    }

    pub(in crate::studio::services) fn mode_allowed(
        &self,
        services: &Catalogue,
        mode: render::VideoMode,
    ) -> bool {
        self.binding
            .inactive
            .as_ref()
            .is_some_and(|v| v.settings.video_mode == mode)
            || self.resolve_active(services).map_or(true, |(p, m)| {
                !shot_ui::typed(p, &m.id) || shot_ui::mode_available(p, &m.id, mode)
            })
    }

    pub(super) fn has_alternate(&self) -> bool {
        self.binding.inactive.is_some()
    }

    pub(in crate::studio::services) fn media_allowed(&self, services: &Catalogue) -> bool {
        self.kind == Kind::Video
            && self.video_mode == render::VideoMode::Reference
            && self.typed(services)
    }

    pub(in crate::studio::services) fn toggle_media(
        &mut self,
        id: Id,
        kind: Kind,
        services: &Catalogue,
    ) {
        if !self.media_allowed(services) || !self.binding.choices.contains(&(id, kind)) {
            return;
        }
        let (slot, seq) = if kind == Kind::Video {
            (SlotKind::Video, &self.binding.videos)
        } else {
            (SlotKind::Audio, &self.binding.audios)
        };
        let before = self.capability(services);
        let mut next = seq.clone();
        if let Some(i) = seq.iter().position(|n| *n == id) {
            next.remove(i);
        } else {
            let Ok((p, m)) = self.resolve_active(services) else {
                return;
            };
            if seq.len() >= p.model_slot_limit(&m.id, Capability::ReferenceToVideo, slot) {
                self.error = format!("当前模型不支持更多{}参考", slot.label());
                return;
            }
            next.push(id);
        }
        if kind == Kind::Video {
            self.binding.videos = next;
        } else {
            self.binding.audios = next;
        }
        self.after_slot_change(services, before);
    }

    pub(in crate::studio::services) fn remove_missing_materials(&mut self, services: &Catalogue) {
        let before = self.capability(services);
        let missing_first = self.video_mode == render::VideoMode::FirstLastFrame
            && self
                .uploads
                .first()
                .is_some_and(|id| !self.available.contains(id));
        self.uploads.retain(|id| self.available.contains(id));
        if missing_first {
            self.binding.tail = self.uploads.pop();
        }
        self.binding
            .videos
            .retain(|id| self.binding.choices.contains(&(*id, Kind::Video)));
        self.binding
            .audios
            .retain(|id| self.binding.choices.contains(&(*id, Kind::Audio)));
        self.after_slot_change(services, before);
    }

    pub(super) fn after_slot_change(&mut self, services: &Catalogue, before: Capability) {
        self.error.clear();
        self.invalidate_plan();
        if self.capability(services) != before || self.typed(services) {
            self.limits_cache.clear();
            self.reconcile_with(services, false);
        }
    }

    pub(super) fn remember_shot(&self, p: &mut NodePrefs) {
        p.service_id = self.selected.clone();
        p.model_id = self.model.clone();
        p.seconds = self.seconds;
        p.resolution = self.resolution.clone();
        p.aspect_ratio = self.aspect_ratio.clone();
        p.generate_audio = self.generate_audio;
        p.seed = self.binding.seed;
        p.continuity_pack_id = self.continuity_pack_id;
        p.anchor_strength = self.anchor_strength;
        p.motion_guidance = self.motion_guidance;
        p.negative_prompt = self.negative_prompt_opt();
        p.no_onscreen_text = self.no_onscreen_text;
        p.shot_scale = self.shot_scale.clone();
        p.performance_mode = self.performance_mode;
        p.lip_sync_window = self.lip_sync_window;
        p.alternate = self.binding.inactive.clone();
        if self.kind == Kind::Video && self.video_mode == render::VideoMode::FirstLastFrame {
            p.video_reference_ids.clear();
            p.audio_reference_ids.clear();
            p.image_reference_ids = Some(Vec::new());
        }
        if self.kind == Kind::Image {
            p.image_reference_ids = Some(self.uploads.clone());
        }
        if self.kind == Kind::Video && self.video_mode == render::VideoMode::Reference {
            p.image_reference_ids = Some(self.uploads.clone());
            p.video_reference_ids = self.binding.videos.clone();
            p.audio_reference_ids = self.binding.audios.clone();
            p.keyframes = (self.first_frame_id.is_some() || self.last_frame_id.is_some())
                .then_some((self.first_frame_id, self.last_frame_id));
        }
    }
}
