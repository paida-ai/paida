//! Model credentials stay on the machine. The project only remembers shot
//! choices. An explicit empty list remains distinct from following old links.
use super::{Board, Draft, HashMap, Id, Kind, NodePrefs, Studio};
use paida_core::render::ShotSettings;

impl From<&ShotSettings> for NodePrefs {
    fn from(p: &ShotSettings) -> Self {
        Self {
            service_id: p.service_id.clone(),
            model_id: p.model_id.clone(),
            seed: p.seed,
            video_mode: p.video_mode,
            image_reference_ids: p.image_reference_ids.clone(),
            video_reference_ids: p.video_reference_ids.clone(),
            audio_reference_ids: p.audio_reference_ids.clone(),
            keyframes: p.keyframes,
            director_sources: p.director_sources.clone(),
            aspect_ratio: p.aspect_ratio.clone(),
            resolution: p.resolution.clone(),
            seconds: p.seconds,
            generate_audio: p.generate_audio,
            count: p.count,
            continuity_pack_id: p.continuity_pack_id,
            anchor_strength: p.anchor_strength,
            motion_guidance: p.motion_guidance,
            negative_prompt: p.negative_prompt.clone(),
            no_onscreen_text: p.no_onscreen_text,
            shot_scale: p.shot_scale.clone(),
            performance_mode: p.performance_mode,
            lip_sync_window: p.lip_sync_window,
            alternate: p.alternate.clone(),
            ..Default::default()
        }
    }
}

impl From<&NodePrefs> for ShotSettings {
    fn from(p: &NodePrefs) -> Self {
        Self {
            service_id: p.service_id.clone(),
            model_id: p.model_id.clone(),
            seed: p.seed,
            video_mode: p.video_mode,
            image_reference_ids: p.image_reference_ids.clone(),
            video_reference_ids: p.video_reference_ids.clone(),
            audio_reference_ids: p.audio_reference_ids.clone(),
            keyframes: p.keyframes,
            director_sources: p.director_sources.clone(),
            aspect_ratio: p.aspect_ratio.clone(),
            resolution: p.resolution.clone(),
            seconds: p.seconds,
            generate_audio: p.generate_audio,
            count: p.count,
            continuity_pack_id: p.continuity_pack_id,
            anchor_strength: p.anchor_strength,
            motion_guidance: p.motion_guidance,
            negative_prompt: p.negative_prompt.clone(),
            no_onscreen_text: p.no_onscreen_text,
            shot_scale: p.shot_scale.clone(),
            performance_mode: p.performance_mode.filter(|m| !m.is_default()),
            lip_sync_window: p.lip_sync_window,
            alternate: p.alternate.clone(),
        }
    }
}

pub(super) fn load(board: &Board) -> HashMap<Id, NodePrefs> {
    board
        .stored_nodes()
        .filter_map(|n| Some((n.id, NodePrefs::from(n.shot.as_deref()?))))
        .collect()
}

impl Draft {
    /// Re-read only the selected shot on undo, remote edits or node copy.
    /// A local control edit wins until the next project synchronization.
    pub(super) fn load_selected_shot(&mut self, board: &Board, selected: Option<Id>) -> bool {
        let Some(id) = selected else {
            return false;
        };
        if self.changed_prefs.contains(&id) {
            return false;
        }
        let Some(node) = board.get(id) else {
            return false;
        };
        if !matches!(node.kind, Kind::Image | Kind::Video) {
            return false;
        }
        match node.shot.as_deref() {
            Some(p) if self.saved_prefs.get(&id).map(ShotSettings::from).as_ref() != Some(p) => {
                if self.owner == Some(id) {
                    self.negative_prompt_edit =
                        rune::TextEdit::new(p.negative_prompt.as_deref().unwrap_or(""));
                    self.lip_sync_start_edit = rune::TextEdit::new(
                        p.lip_sync_window
                            .map(|w| w.start_ms.to_string())
                            .unwrap_or_default(),
                    );
                    self.lip_sync_end_edit = rune::TextEdit::new(
                        p.lip_sync_window
                            .map(|w| w.end_ms.to_string())
                            .unwrap_or_default(),
                    );
                }
                self.saved_prefs.insert(id, NodePrefs::from(p));
                true
            }
            None => {
                if self.owner == Some(id) {
                    if !self.negative_prompt_edit.text.is_empty() {
                        self.negative_prompt_edit = rune::TextEdit::new("");
                    }
                    if !self.lip_sync_start_edit.text.is_empty() {
                        self.lip_sync_start_edit = rune::TextEdit::new("");
                    }
                    if !self.lip_sync_end_edit.text.is_empty() {
                        self.lip_sync_end_edit = rune::TextEdit::new("");
                    }
                }
                self.saved_prefs.remove(&id).is_some()
            }
            _ => false,
        }
    }
}

impl Studio {
    pub(super) fn sync_shot_settings(&mut self) -> bool {
        let mut dirty = false;
        if let Some(id) = self.draft.owner
            && !self.draft.negative_prompt_edit.is_composing()
            && self
                .session
                .board
                .get(id)
                .is_some_and(|n| matches!(n.kind, Kind::Image | Kind::Video))
        {
            let trimmed = self.draft.negative_prompt_edit.text.trim();
            let desired = (!trimmed.is_empty()).then(|| trimmed.to_owned());
            let current = self
                .draft
                .prefs_for(id)
                .and_then(|p| p.negative_prompt.clone());
            if desired != current {
                self.draft.prefs_mut(id).negative_prompt = desired;
            }
        }
        for id in std::mem::take(&mut self.draft.changed_prefs) {
            let Some(node) = self.session.board.get(id) else {
                continue;
            };
            if !matches!(node.kind, Kind::Image | Kind::Video) {
                continue;
            }
            let Some(local) = self.draft.prefs_for(id) else {
                continue;
            };
            let shot = ShotSettings::from(local);
            if node.shot.as_deref().is_some_and(|s| s == &shot)
                || node.shot.is_none() && shot == ShotSettings::default()
            {
                continue;
            }
            if let Err(error) =
                self.session
                    .update_node_with_shot(id, None, None, None, None, None, Some(shot))
            {
                self.session.jobs.note(error);
                self.draft.load_selected_shot(&self.session.board, Some(id));
            }
            dirty = true;
        }
        let key = (self.session.revision, self.current());
        if self.draft.checked_shot != Some(key) {
            self.draft.checked_shot = Some(key);
            dirty |= self.draft.load_selected_shot(&self.session.board, key.1);
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paida_core::render::VideoMode;

    #[test]
    fn reopen_keeps_shot_roles_and_only_explicit_parameters_without_routing_details() {
        let mut board = Board::default();
        let first = board.add(Kind::Image, [0., 0.], "首帧");
        let sound = board.add(Kind::Audio, [0., 300.], "雨声");
        let id = board.add(Kind::Video, [500., 0.], "走向镜头");
        board.connect(first, id);
        board.connect(sound, id);
        let mut node = board.get(id).unwrap().clone();
        let shot = ShotSettings {
            service_id: Some("local".into()),
            model_id: Some("h3".into()),
            resolution: Some("720P".into()),
            keyframes: Some((None, Some(first))),
            image_reference_ids: Some(vec![]),
            audio_reference_ids: vec![sound],
            seed: Some(55),
            seconds: Some(5),
            video_mode: VideoMode::Reference,
            ..Default::default()
        };
        node.shot = Some(Box::new(shot.clone()));
        board.put(node);
        let disk = board.to_json().unwrap();
        let loaded = Board::from_json(&disk).unwrap();
        let draft = Draft::new(&loaded, Some(id));
        let read = ShotSettings::from(draft.prefs_for(id).unwrap());
        assert_eq!(read, shot);
        assert_eq!(read.aspect_ratio, None);
        let json = serde_json::to_value(&read).unwrap();
        for private in ["flow", "workflow", "variant_id", "steps", "nodes"] {
            assert!(json.get(private).is_none());
        }
        assert_eq!(read.image_reference_ids, Some(vec![]));
        assert_eq!(read.keyframes, Some((None, Some(first))));
    }
}
