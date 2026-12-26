//! Audition and import go through the existing audio host. The dialog never
//! accepts filenames from MCP and the render receives only an approved node ID.
use super::*;
use paida_core::audio::{AudioAsset, is_audio_extension};

pub(super) const PAGE: usize = 2;

pub(super) fn list(s: &Studio) -> Vec<Sound> {
    let mut sounds: Vec<_> = s
        .board
        .nodes
        .values()
        .filter_map(|node| {
            if node.kind != Kind::Audio {
                return None;
            }
            let audio = node.audio.as_ref()?;
            Some(Sound {
                node: node.id,
                asset: audio.id,
            })
        })
        .collect();
    sounds.sort_by_key(|sound| sound.node);
    sounds
}

pub(super) fn resolve(s: &Studio, sound: Sound) -> Option<&AudioAsset> {
    let node = s.board.get(sound.node)?;
    let audio = node.audio.as_ref()?;
    (node.kind == Kind::Audio && audio.id == sound.asset).then_some(audio)
}

pub(super) fn long_enough(audio: &AudioAsset, timing: &Timing) -> bool {
    // WAV metadata may round down a fractional millisecond. The core checks
    // exact PCM sample counts, activity and DC after the user clicks save.
    audio.duration_ms >= u64::from(timing.frames) * 1_000 / u64::from(timing.fps)
}

impl Studio {
    pub(super) fn recut_reveal_sound(&mut self) {
        let Some(sound) = self
            .recut
            .as_ref()
            .and_then(|ed| ed.timeline.as_ref()?.draft.sound)
        else {
            return;
        };
        let index = list(self).iter().position(|s| *s == sound).unwrap_or(0);
        if let Some(ed) = &mut self.recut {
            ed.sound_page = index / PAGE;
        }
    }

    pub(super) fn recut_pick_sound(&mut self, sound: Sound) {
        let valid = resolve(self, sound).is_some();
        let Some(ed) = self.recut.as_mut().filter(|e| e.editable()) else {
            return;
        };
        if !valid {
            ed.error = Some("环境声已变更，请重新选择".into());
            return;
        }
        ed.error = None;
        if let Some(line) = &mut ed.timeline {
            line.change(|draft| draft.sound = Some(sound));
        }
        if !self.audio.engine.is_playing_asset(sound.node, sound.asset) {
            self.stop_audio_playback();
        }
        self.recut_reveal_sound();
    }

    pub(super) fn recut_listen(&mut self, sound: Sound, unmute: bool) {
        let Some(audio) = resolve(self, sound) else {
            return;
        };
        let duration = audio.duration_ms;
        let Some(ed) = self.recut.as_mut().filter(|e| e.editable()) else {
            return;
        };
        ed.error = None;
        if unmute && self.audio.engine.muted() {
            self.audio.engine.toggle_mute();
        }
        paida_feature_audio::toggle_playback(self, sound.node, sound.asset, duration);
        if let paida_feature_audio::AudioPlayState::Failed(err) =
            self.audio.engine.state_for(sound.node, sound.asset)
            && let Some(ed) = &mut self.recut
        {
            ed.error = Some(err);
        }
    }

    pub(super) fn recut_import_dialog(&mut self, tx: &mut Tx) {
        let Some(ed) = self.recut.as_ref().filter(|e| e.editable()) else {
            return;
        };
        let instance = Arc::clone(&ed.instance);
        let options = rune::FileDialogOptions {
            title: "导入一条环境声到当前画布".into(),
            ..Default::default()
        };
        tx.open_files(options, move |s: &mut Studio, answer, tx| {
            let Some(ed) = &s.recut else { return };
            if !Arc::ptr_eq(&instance, &ed.instance) {
                return;
            }
            match answer {
                Ok(Some(files)) => s.recut_import(&files, tx),
                Err(_) => s.recut.as_mut().unwrap().error = Some("无法打开音频，请重新选择".into()),
                Ok(None) => {}
            }
            tx.instant();
        });
    }

    pub(super) fn recut_import(&mut self, files: &[PathBuf], tx: &mut Tx) {
        let Some(ed) = self.recut.as_ref().filter(|e| e.editable()) else {
            return;
        };
        if self.project_transition_pending() || !ed.valid(self) {
            return;
        }
        let result = match files {
            [file]
                if file
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(is_audio_extension) =>
            {
                self.stop_audio_playback();
                self.pause_recut_video();
                self.session.queue_import(None, file.clone())
            }
            [_] => Err("请选择 WAV、MP3、M4A、OGG、FLAC 或 AAC 音频".to_string()),
            _ => Err("请一次导入一条环境声".to_string()),
        };
        if let Some(ed) = &mut self.recut {
            match result {
                Ok(id) => {
                    ed.error = None;
                    ed.pending = Some(Pending::Import(id));
                }
                Err(err) => ed.error = Some(err),
            }
        }
        tx.instant();
    }
}
