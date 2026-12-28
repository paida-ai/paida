//! Dialogue performance mode compilation, A5 mismatch diagnostics, and
//! anti-mouth-speaking / clean-spoken prompt directives (ADR 0016).
//! Never mutates `node.prompt` on canvas or injects off-screen line text into
//! silent positive prompts.
use super::{Options, consistency::ResolvedInputs};
use crate::{
    Session,
    canvas::Id,
    dialogue::DialogueDelivery,
    generation::{PerformanceMode, validate_lip_sync_window},
    session::Result,
};
use std::collections::BTreeSet;

/// Negative baseline appended in `SilentListen` mode to prevent on-camera
/// listeners from mouthing off-screen/telephone dialogue or triggering caller insets.
pub const ANTI_MOUTH_SPEAKING_NEGATIVE_BASELINE: &str = "talking, speaking, open mouth, moving lips, lip movement, shouting, split screen, picture-in-picture, caller inset, extra person";

/// Clean live-action directive used under `LipSync` / `VoiceGuide` so anti-text
/// hygiene never conflicts with spoken mouth articulation (omits "silent visual acting").
pub const CLEAN_SPOKEN_DIRECTIVE: &str = "Clean live-action cinematic footage, continuous pure photographic frame, natural spoken performance with zero onscreen captions or subtitles.";

const SILENT_LISTEN_DIRECTIVE: &str = "The on-camera subject listens attentively in complete silence with lips naturally closed and subtle eye expression; does not speak or mouth words; off-screen speaker never appears in frame.";

const AMBIENT_ONLY_DIRECTIVE: &str = "Pure ambient live-action scene with natural environmental atmosphere and no spoken dialogue or mouth movement.";

pub(super) struct CompiledDialogue {
    pub preamble_lines: Vec<String>,
    pub trailing_directive: Option<&'static str>,
    pub extra_negative: Option<&'static str>,
    pub warnings: Vec<String>,
    pub active_line_ids: Vec<Id>,
}

fn picture_index(resolved: &ResolvedInputs, target_id: Id) -> Option<usize> {
    if let Some(idx) = resolved
        .originals
        .iter()
        .position(|(id, _)| *id == target_id)
    {
        return Some(idx + 1);
    }
    let k = resolved.originals.len();
    if resolved
        .first_frame
        .as_ref()
        .is_some_and(|(id, _)| *id == target_id)
    {
        return Some(k + 1);
    }
    if resolved
        .last_frame
        .as_ref()
        .is_some_and(|(id, _)| *id == target_id)
    {
        return Some(k + usize::from(resolved.first_frame.is_some()) + 1);
    }
    None
}

fn picture_tag(resolved: &ResolvedInputs, target_id: Id, use_tags: bool) -> Option<String> {
    let num = picture_index(resolved, target_id)?;
    Some(if use_tags {
        format!("<Picture {num}>")
    } else {
        format!("参考图 {num}")
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn compile_dialogue(
    session: &Session,
    target: Id,
    resolved: &ResolvedInputs,
    options: &Options,
    use_picture_tags: bool,
    audio_count: usize,
    supports_neg: bool,
    cfg_inactive_tela: bool,
) -> Result<CompiledDialogue> {
    let mode = options.performance_mode.unwrap_or(PerformanceMode::Auto);
    if let Some(win) = options.lip_sync_window {
        if mode != PerformanceMode::LipSync {
            return Err("局部口型同步区间仅在「口型同步」表演模式下有效".into());
        }
        validate_lip_sync_window(win)?;
    }

    let mut preamble_lines = Vec::new();
    let mut trailing_directive = None;
    let mut extra_negative = None;
    let mut warnings = Vec::new();
    let mut active_line_ids = Vec::new();

    let track = session
        .board
        .get(target)
        .and_then(|n| n.dialogue.as_deref());

    let mut on_camera_speakers = BTreeSet::new();
    let mut off_screen_speakers = BTreeSet::new();
    let mut has_unmuted_spoken = false;
    let mut has_unmuted_offscreen = false;

    if let Some(track) = track {
        warnings.extend(session.dialogue_warnings(track));
        for line in &track.lines {
            if line.muted {
                continue;
            }
            active_line_ids.push(line.line_id);
            match line.delivery {
                DialogueDelivery::SpeakingOnCamera => {
                    has_unmuted_spoken = true;
                    if let Some(sid) = line.speaker_node_id {
                        on_camera_speakers.insert(sid);
                    }
                }
                DialogueDelivery::OffScreen | DialogueDelivery::PhoneLine => {
                    has_unmuted_offscreen = true;
                    if let Some(sid) = line.speaker_node_id {
                        off_screen_speakers.insert(sid);
                    }
                }
            }
        }
        // Warn when an off-screen/phone-only speaker was accidentally placed into picture refs or frame anchors.
        for &sid in &off_screen_speakers {
            if !track.on_camera_node_ids.contains(&sid)
                && !on_camera_speakers.contains(&sid)
                && (picture_index(resolved, sid).is_some()
                    || resolved.trace_first_frame_id == Some(sid)
                    || resolved.trace_last_frame_id == Some(sid))
            {
                warnings.push(format!(
                    "画外/电话角色 [{sid}] 不在出镜名单内却被加入了画面参考图或首尾锚点，可能导致画外人物误入画；请将其从锁定包、参考图或锚点移除"
                ));
            }
        }
    }

    match mode {
        PerformanceMode::Auto => {}
        PerformanceMode::SilentListen => {
            if audio_count > 0 {
                return Err(
                    "闭嘴聆听模式严禁上传画外或电话人声至视频模型，请移除音频参考并在回片后使用本地对白合轨"
                        .into(),
                );
            }
            if options.generate_audio == Some(true) {
                return Err(
                    "闭嘴聆听模式须保持视频静音生成，请关闭成片声音并在回片后本地合轨".into(),
                );
            }
            if has_unmuted_spoken {
                warnings.push(
                    "当前镜头对白轨包含出镜开口对白，却选择了「闭嘴聆听」模式；如需开口请改选「口型同步」"
                        .into(),
                );
            }
            if let Some(track) = track {
                let tags: Vec<String> = track
                    .on_camera_node_ids
                    .iter()
                    .filter_map(|&cid| picture_tag(resolved, cid, use_picture_tags))
                    .collect();
                if !tags.is_empty() {
                    preamble_lines.push(format!("出镜静听主体：{}（全程闭嘴倾听）", tags.join("、")));
                }
            }
            trailing_directive = Some(SILENT_LISTEN_DIRECTIVE);
            if supports_neg {
                extra_negative = Some(ANTI_MOUTH_SPEAKING_NEGATIVE_BASELINE);
            } else {
                warnings.push(
                    "当前模型不支持负向提示词，闭嘴聆听仅依赖正向指令保护".into(),
                );
            }
            if cfg_inactive_tela {
                warnings.push(
                    "闭嘴聆听模式建议在模型设置中开启 CFG = 2.0，以强化防张嘴与防画内字幕负向引导"
                        .into(),
                );
            }
        }
        PerformanceMode::LipSync => {
            if has_unmuted_offscreen && !has_unmuted_spoken {
                warnings.push(
                    "当前镜头对白轨仅包含画外/电话声，建议改用「闭嘴聆听」模式并在回片后本地合轨，避免出镜角色替画外人张嘴"
                        .into(),
                );
            }
            let speaker_tags: Vec<String> = on_camera_speakers
                .iter()
                .filter_map(|&sid| picture_tag(resolved, sid, use_picture_tags))
                .collect();
            let audio_ref = if use_picture_tags { "<Audio 1>" } else { "参考音频 1" };
            if !speaker_tags.is_empty() {
                preamble_lines.push(format!(
                    "On-camera speaker {} delivers spoken dialogue naturally in exact lip-sync with {audio_ref}, clear natural mouth articulation and realistic breathing pauses",
                    speaker_tags.join(", ")
                ));
            } else {
                preamble_lines.push(format!(
                    "On-camera subject speaks naturally in exact lip-sync with {audio_ref}, clear natural mouth articulation and realistic breathing pauses"
                ));
            }
            if let Some(track) = track {
                let silent_tags: Vec<String> = track
                    .on_camera_node_ids
                    .iter()
                    .filter(|cid| !on_camera_speakers.contains(cid))
                    .filter_map(|&cid| picture_tag(resolved, cid, use_picture_tags))
                    .collect();
                if !silent_tags.is_empty() {
                    preamble_lines.push(format!(
                        "Silent on-camera listener {} keeps lips closed attentively without speaking",
                        silent_tags.join(", ")
                    ));
                }
            }
        }
        PerformanceMode::VoiceGuide => {}
        PerformanceMode::AmbientOnly => {
            if audio_count > 0 {
                return Err("纯环境模式不支持上传参考音频，请移除音频参考".into());
            }
            if has_unmuted_spoken {
                warnings.push(
                    "当前镜头对白轨包含出镜开口对白，却选择了「纯环境」模式".into(),
                );
            }
            trailing_directive = Some(AMBIENT_ONLY_DIRECTIVE);
        }
    }

    Ok(CompiledDialogue {
        preamble_lines,
        trailing_directive,
        extra_negative,
        warnings,
        active_line_ids,
    })
}
