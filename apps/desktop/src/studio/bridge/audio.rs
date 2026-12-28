//! Data-only `audio_player` desktop bridge endpoint wired through `AudioHost`.
//! Accepts node/asset IDs and playback actions only — never paths or bytes.
use super::Studio;
use crate::canvas::Kind;
use paida_feature_audio::{
    AudioHost, AudioPlayState, play_range, retry_playback, seek_ratio, stop_playback,
    toggle_playback,
};
use paida_service::{AudioPlayer, AudioPlayerAction, Output};
use serde_json::{Value, json};

fn sanitize_error(msg: &str) -> &str {
    if msg.contains('/') || msg.contains('\\') {
        "音频播放失败，请检查项目素材"
    } else {
        msg
    }
}

fn mode_name(state: &AudioPlayState) -> &'static str {
    match state {
        AudioPlayState::Idle => "Idle",
        AudioPlayState::Playing => "Playing",
        AudioPlayState::Paused => "Paused",
        AudioPlayState::Ended => "Ended",
        AudioPlayState::Failed(_) => "Failed",
    }
}

struct AudioTargetRef {
    node_id: u64,
    asset_id: u64,
    duration_ms: u64,
}

impl Studio {
    fn resolve_audio_target(&self, p: &AudioPlayer) -> Result<AudioTargetRef, String> {
        let active = AudioHost::audio_engine(self).active_target();
        let node_id = p
            .node_id
            .or_else(|| active.map(|t| t.node_id))
            .ok_or("找不到此音频节点")?;
        let node = self.board.project_node(node_id).ok_or("找不到此音频节点")?;
        if node.kind != Kind::Audio {
            return Err("目标节点不是音频节点".into());
        }
        let asset = node.audio.as_ref().ok_or("节点没有音频素材")?;
        if let Some(expected_asset) = p.asset_id
            && asset.id != expected_asset
        {
            return Err("找不到此音频资产".into());
        }
        Ok(AudioTargetRef {
            node_id,
            asset_id: asset.id,
            duration_ms: asset.duration_ms,
        })
    }

    fn audio_status_json(&self, focus: Option<&AudioTargetRef>) -> Value {
        let engine = AudioHost::audio_engine(self);
        let fallback_active = engine.active_target().map(|t| {
            let duration_ms = self
                .board
                .project_node(t.node_id)
                .and_then(|n| n.audio.as_ref())
                .filter(|a| a.id == t.asset_id)
                .map_or(0, |a| a.duration_ms);
            AudioTargetRef {
                node_id: t.node_id,
                asset_id: t.asset_id,
                duration_ms,
            }
        });
        let shown = focus.or(fallback_active.as_ref());
        let (node_id, asset_id, position, duration, mode, error) = if let Some(t) = shown {
            let state = engine.state_for(t.node_id, t.asset_id);
            let pos_ms = engine.position_ms(t.node_id, t.asset_id, t.duration_ms);
            let err = match &state {
                AudioPlayState::Failed(msg) => Some(sanitize_error(msg).to_owned()),
                _ => None,
            };
            (
                Some(t.node_id),
                Some(t.asset_id),
                pos_ms as f64 / 1000.,
                t.duration_ms as f64 / 1000.,
                mode_name(&state),
                err,
            )
        } else {
            (None, None, 0., 0., "Idle", None)
        };
        let active_range = engine.active_range();
        json!({
            "revision": self.session.revision,
            "node_id": node_id,
            "asset_id": asset_id,
            "position": position,
            "duration": duration,
            "mode": mode,
            "muted": engine.muted(),
            "start_ms": active_range.and_then(|(s, _, _)| s),
            "end_ms": active_range.and_then(|(_, e, _)| e),
            "phone_filter": active_range.is_some_and(|(_, _, phone)| phone),
            "error": error,
        })
    }

    pub(in crate::studio) fn external_audio_player(&mut self, p: AudioPlayer) -> Output {
        use AudioPlayerAction::*;
        let focus = match p.action {
            Status => {
                if p.node_id.is_some() || p.asset_id.is_some() {
                    Some(self.resolve_audio_target(&p)?)
                } else {
                    None
                }
            }
            Stop => {
                stop_playback(self);
                None
            }
            Play => {
                let target = self.resolve_audio_target(&p)?;
                if AudioHost::resolve_audio_path(self, target.node_id, target.asset_id).is_none() {
                    return Err("找不到安全的本地 WAV 音频文件".into());
                }
                if p.start_ms.is_some() || p.end_ms.is_some() || p.phone_filter {
                    play_range(
                        self,
                        target.node_id,
                        target.asset_id,
                        target.duration_ms,
                        p.start_ms,
                        p.end_ms,
                        p.phone_filter,
                    )?;
                } else {
                    let state =
                        AudioHost::audio_engine(self).state_for(target.node_id, target.asset_id);
                    match state {
                        AudioPlayState::Playing
                            if AudioHost::audio_engine(self).active_range().is_none() => {}
                        AudioPlayState::Failed(_) => {
                            retry_playback(
                                self,
                                target.node_id,
                                target.asset_id,
                                target.duration_ms,
                            );
                        }
                        _ => {
                            toggle_playback(
                                self,
                                target.node_id,
                                target.asset_id,
                                target.duration_ms,
                            );
                        }
                    }
                }
                Some(target)
            }
            Pause => {
                let target = self.resolve_audio_target(&p)?;
                let matches_active = AudioHost::audio_engine(self)
                    .active_target()
                    .is_some_and(|t| t.node_id == target.node_id && t.asset_id == target.asset_id);
                if matches_active {
                    AudioHost::audio_engine_mut(self).pause();
                }
                Some(target)
            }
            Seek => {
                let target = self.resolve_audio_target(&p)?;
                let seconds = p
                    .seconds
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .ok_or("请指定有效播放位置")?;
                if AudioHost::resolve_audio_path(self, target.node_id, target.asset_id).is_none() {
                    return Err("找不到安全的本地 WAV 音频文件".into());
                }
                if target.duration_ms == 0 {
                    return Err("音频时长无效，无法定位".into());
                }
                let matches_active = AudioHost::audio_engine(self)
                    .active_target()
                    .is_some_and(|t| t.node_id == target.node_id && t.asset_id == target.asset_id);
                if matches_active {
                    AudioHost::audio_engine_mut(self).pause();
                }
                let ratio = ((seconds * 1000.) / target.duration_ms as f64).clamp(0., 1.) as f32;
                seek_ratio(
                    self,
                    target.node_id,
                    target.asset_id,
                    target.duration_ms,
                    ratio,
                );
                Some(target)
            }
        };
        Ok(self.audio_status_json(focus.as_ref()))
    }
}
