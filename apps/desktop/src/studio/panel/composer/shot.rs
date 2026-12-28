//! Resolve the chosen model and the roles of its input materials. Connected
//! files remain in the project when an operator switches shot drafts.
use super::*;
use crate::{
    canvas::Id,
    studio::{
        panel::{NodePrefs, media_editor},
        services::shot_ui::{self, ShotParameters},
    },
};
use paida_generation::AudioControl;

pub(in crate::studio::panel) fn image_ids(s: &Studio, id: Id) -> Vec<Id> {
    s.draft
        .prefs_for(id)
        .and_then(|p| p.image_reference_ids.clone())
        .unwrap_or_else(|| s.session.linked_images(id))
}

pub(in crate::studio::panel) fn profile_model<'a>(
    s: &'a Studio,
    prefs: &NodePrefs,
    wanted: Capability,
) -> (Option<&'a Profile>, Option<ModelEntry>) {
    let services = &s.session.services;
    let profile = if let Some(sid) = prefs.service_id.as_deref() {
        services
            .profiles()
            .iter()
            .find(|p| p.id == sid && p.enabled)
    } else {
        services.resolve(wanted, None).ok().or_else(|| {
            services.profiles().iter().find(|p| {
                p.enabled
                    && p.effective_models().iter().any(|m| {
                        p.has_model_routes(&m.id)
                            && m.capabilities.iter().any(|&cap| {
                                cap.video() == wanted.video()
                                    && !cap.mask()
                                    && (cap.video() || cap.image())
                                    && p.supports_model_route(&m.id, cap)
                            })
                    })
            })
        })
    };
    let model = profile.and_then(|p| {
        if let Some(id) = prefs.model_id.as_deref() {
            p.find_model(id)
        } else {
            p.select_model(wanted, None)
                .ok()
                .or_else(|| p.models_for(wanted).into_iter().next())
                .or_else(|| {
                    p.effective_models().into_iter().find(|m| {
                        shot_ui::typed(p, &m.id)
                            && m.capabilities.iter().any(|&cap| {
                                cap.video() == wanted.video()
                                    && !cap.mask()
                                    && (cap.video() || cap.image())
                                    && p.supports_model_route(&m.id, cap)
                            })
                    })
                })
        }
    });
    (profile, model)
}

impl<'a> ResolvedMedia<'a> {
    pub(in crate::studio::panel) fn typed(&self) -> bool {
        self.profile
            .zip(self.model.as_ref())
            .is_some_and(|(p, m)| shot_ui::typed(p, &m.id))
    }

    pub(in crate::studio::panel) fn audio_toggle(&self) -> bool {
        if self.typed() {
            self.spec.as_ref().is_some_and(|f| {
                f.audio == AudioControl::Toggle && shot_ui::editable(f, "generate_audio")
            })
        } else {
            self.constraints
                .as_ref()
                .is_some_and(|c| c.supports_audio_toggle)
        }
    }
}

impl Studio {
    pub(in crate::studio::panel) fn set_node_values(&mut self, id: Id, v: ShotParameters) {
        let prefs = self.draft.prefs_mut(id);
        prefs.seed = v.seed;
        prefs.aspect_ratio = v.aspect_ratio;
        prefs.resolution = v.resolution;
        prefs.seconds = v.seconds;
        prefs.generate_audio = v.generate_audio;
        prefs.anchor_strength = v.anchor_strength;
        prefs.motion_guidance = v.motion_guidance;
        prefs.negative_prompt = v.negative_prompt.clone();
        prefs.no_onscreen_text = v.no_onscreen_text;
        prefs.shot_scale = v.shot_scale;
        prefs.performance_mode = v.performance_mode.filter(|m| !m.is_default());
        prefs.lip_sync_window = if prefs.performance_mode
            == Some(paida_generation::PerformanceMode::LipSync)
        {
            v.lip_sync_window
        } else {
            None
        };
        let win = prefs.lip_sync_window;
        prefs.count = 1;
        if self.draft.owner == Some(id) {
            let next_neg = v.negative_prompt.as_deref().unwrap_or("");
            if self.draft.negative_prompt_edit.text != next_neg {
                self.draft.negative_prompt_edit = rune::TextEdit::new(next_neg);
            }
            let ns = win.map(|w| w.start_ms.to_string()).unwrap_or_default();
            let ne = win.map(|w| w.end_ms.to_string()).unwrap_or_default();
            if self.draft.lip_sync_start_edit.text != ns {
                self.draft.lip_sync_start_edit = rune::TextEdit::new(&ns);
            }
            if self.draft.lip_sync_end_edit.text != ne {
                self.draft.lip_sync_end_edit = rune::TextEdit::new(&ne);
            }
        }
    }

    pub(in crate::studio) fn pin_node_model(&mut self, id: Id) {
        let Some(n) = self.board.get(id) else {
            return;
        };
        let rm = resolve_media(self, n);
        if !matches!(n.kind, Kind::Image | Kind::Video) || !rm.typed() {
            return;
        }
        let profile = rm.profile.map(|p| p.id.clone());
        let model = rm.model.map(|m| m.id);
        let prefs = self.draft.prefs_mut(id);
        prefs.service_id = profile;
        prefs.model_id = model;
        prefs.count = 1;
    }

    pub(in crate::studio::panel) fn node_mode(&mut self, id: Id, mode: render::VideoMode) {
        let Some(n) = self.board.get(id) else {
            return;
        };
        if n.kind != Kind::Video {
            return;
        }
        let media = resolve_media(self, n);
        let typed = media.typed();
        let current = self.draft.prefs_for(id).cloned().unwrap_or_default();
        if current.video_mode == mode {
            return;
        }
        if !typed && current.alternate.is_none() {
            self.draft.prefs_mut(id).video_mode = mode;
            return;
        }
        if let Some((p, m)) = media.profile.zip(media.model.as_ref())
            && current.alternate.is_none()
            && !shot_ui::mode_available(p, &m.id, mode)
        {
            self.session
                .jobs
                .note("当前模型不支持此模式，请更换模型或检查设置");
            return;
        }
        self.sync_text();
        self.pin_node_model(id);
        let mut prefs = self.draft.prefs_for(id).cloned().unwrap_or_default();
        if prefs.video_mode == render::VideoMode::Reference {
            prefs.image_reference_ids = Some(image_ids(self, id));
        }
        let defaults = NodePrefs {
            service_id: prefs.service_id.clone(),
            model_id: prefs.model_id.clone(),
            video_mode: mode,
            keyframes: (mode == render::VideoMode::FirstLastFrame).then_some((None, None)),
            image_reference_ids: Some(Vec::new()),
            continuity_pack_id: prefs.continuity_pack_id,
            no_onscreen_text: prefs.no_onscreen_text,
            negative_prompt: prefs.negative_prompt.clone(),
            shot_scale: prefs.shot_scale.clone(),
            performance_mode: prefs.performance_mode,
            lip_sync_window: prefs.lip_sync_window,
            ..Default::default()
        };
        let (mut next, text) = prefs
            .alternate
            .take()
            .filter(|other| other.settings.video_mode == mode)
            .map(|other| (NodePrefs::from(other.settings.as_ref()), other.prompt))
            .unwrap_or_else(|| (defaults, String::new()));
        next.alternate = Some(render::AlternateShot {
            prompt: self.draft.input.text.clone(),
            settings: Box::new(render::ShotSettings::from(&prefs)),
        });
        *self.draft.prefs_mut(id) = next;
        self.draft.input = media_editor(&text);
        self.draft.group = None;
        self.sync_text();
        self.pin_node_model(id);
    }
}

pub(in crate::studio::panel) fn slot_available(s: &Studio, target: Id, kind: Kind) -> usize {
    let Some(node) = s.board.get(target) else {
        return 0;
    };
    if node.kind != Kind::Video
        || s.draft
            .prefs_for(target)
            .is_some_and(|p| p.video_mode == render::VideoMode::FirstLastFrame)
    {
        return 0;
    }
    let resolved = resolve_media(s, node);
    let Some((p, m)) = resolved.profile.zip(resolved.model.as_ref()) else {
        return 0;
    };
    let cap = Capability::ReferenceToVideo;
    let slot = match kind {
        Kind::Video => paida_generation::SlotKind::Video,
        Kind::Audio => paida_generation::SlotKind::Audio,
        _ => return 0,
    };
    p.model_slot_limit(&m.id, cap, slot)
}

pub(super) fn selected(s: &Studio, target: Id, kind: Kind) -> &[Id] {
    let Some(p) = s.draft.prefs_for(target) else {
        return &[];
    };
    match kind {
        Kind::Video => &p.video_reference_ids,
        Kind::Audio => &p.audio_reference_ids,
        _ => &[],
    }
}

pub(super) fn choose_media(s: &mut Studio, target: Id, id: Id, insert: bool, tx: &mut Tx) {
    let Some(n) = s.board.get(id) else {
        return;
    };
    let kind = n.kind;
    if !matches!(kind, Kind::Video | Kind::Audio)
        || s.current() != Some(target)
        || s.draft.input.is_composing()
    {
        return;
    }
    let mut ids = selected(s, target, kind).to_vec();
    if let Some(index) = ids.iter().position(|from| *from == id) {
        if !insert {
            ids.remove(index);
        }
    } else {
        if ids.len() >= slot_available(s, target, kind) {
            s.session
                .jobs
                .note("当前模型不支持更多此类素材，请先调整参考或模型");
            return;
        }
        if !s.board.has_link(id, target) {
            s.edit(paida_service::Operation::Connect(
                paida_service::operations::Link {
                    from: id,
                    to: target,
                },
            ));
            if !s.board.has_link(id, target) {
                return;
            }
        }
        ids.push(id);
    }
    let p = s.draft.prefs_mut(target);
    if kind == Kind::Video {
        p.video_reference_ids = ids;
    } else {
        p.audio_reference_ids = ids;
    }
    if insert {
        let (key, text) = if kind == Kind::Video {
            (format!("video-{id}"), render::video_mention(id))
        } else {
            (format!("audio-{id}"), render::audio_mention(id))
        };
        s.draft.input.insert_pill(key, &text);
        s.sync_text();
        tx.focus("node-prompt", false);
    }
    s.pin_node_model(target);
    s.draft.close_popover();
    tx.instant();
}

/// Stable IDs remain in the prompt and project. Ordinals here are derived in
/// the same per-kind order that the planner uses to produce wire markers.
pub(super) fn ordered_references(s: &Studio, n: &Node) -> Vec<(Id, usize)> {
    if !matches!(n.kind, Kind::Video | Kind::Image) || !resolve_media(s, n).typed() {
        return Vec::new();
    }
    let mut images = image_ids(s, n.id);
    if s.draft
        .prefs_for(n.id)
        .is_none_or(|p| p.image_reference_ids.is_none())
    {
        s.draft.order_director_sources(n.id, &mut images);
    }
    let pack_ids: Vec<Id> = super::anchors::pack_assets(s, n.id)
        .into_iter()
        .map(|(pid, _)| pid)
        .collect();
    let (anchor_first, anchor_last) = super::anchors::resolve_reference_anchors(s, n.id);
    images.retain(|id| {
        !pack_ids.contains(id) && Some(*id) != anchor_first && Some(*id) != anchor_last
    });
    let mut all = Vec::new();
    let mut pic_order = 0usize;
    for &id in &pack_ids {
        pic_order += 1;
        all.push((id, pic_order));
    }
    for &id in &images {
        pic_order += 1;
        all.push((id, pic_order));
    }
    for ids in [
        selected(s, n.id, Kind::Video),
        selected(s, n.id, Kind::Audio),
    ] {
        all.extend(ids.iter().enumerate().map(|(index, &id)| (id, index + 1)));
    }
    all
}

impl Studio {
    pub(in crate::studio) fn reorder_node_source(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if !e.mods.shift || !matches!(e.key, Key::Left | Key::Up | Key::Right | Key::Down) {
            return false;
        }
        let Some(key) = tx.focused() else {
            return false;
        };
        let Some(source) = key
            .strip_prefix("ref-")
            .or_else(|| key.strip_prefix("node-ref-opt-"))
            .and_then(|id| id.parse::<u64>().ok())
        else {
            return false;
        };
        let Some(target) = self.current() else {
            return false;
        };
        let Some(node) = self.board.get(target) else {
            return false;
        };
        let Some(kind) = self.board.get(source).map(|n| n.kind) else {
            return false;
        };
        if !self.ordinary_media(node)
            || !self.board.has_link(source, target)
            || !resolve_media(self, node).typed()
            || self
                .draft
                .prefs_for(target)
                .is_some_and(|p| p.video_mode == render::VideoMode::FirstLastFrame)
        {
            return false;
        }
        let mut ids = if kind == Kind::Image {
            let mut images = image_ids(self, target);
            if self
                .draft
                .prefs_for(target)
                .is_none_or(|p| p.image_reference_ids.is_none())
            {
                self.draft.order_director_sources(target, &mut images);
            }
            images
        } else {
            selected(self, target, kind).to_vec()
        };
        let Some(pos) = ids.iter().position(|v| *v == source) else {
            return false;
        };
        let next = if matches!(e.key, Key::Right | Key::Down) {
            (pos + 1).min(ids.len() - 1)
        } else {
            pos.saturating_sub(1)
        };
        if next != pos {
            ids.swap(pos, next);
            let p = self.draft.prefs_mut(target);
            match kind {
                Kind::Image => p.image_reference_ids = Some(ids),
                Kind::Video => p.video_reference_ids = ids,
                Kind::Audio => p.audio_reference_ids = ids,
                _ => return false,
            }
            self.pin_node_model(target);
            tx.instant();
        }
        true
    }
}
