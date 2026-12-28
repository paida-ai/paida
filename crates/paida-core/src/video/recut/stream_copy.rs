//! Preserve exact H.264 access units for a soundtrack-only edit. Every check
//! uses the frozen MP4, never its filename, prompt, player proxy or prior receipt.
use super::{Ambience, Recut, SourceInfo, TempAudio, Temporary, render};
use crate::video::packet_verify::probe_h264_packets;
use std::sync::atomic::AtomicBool;

/// If remuxing cannot be proven safe, discard its temporary files and use
/// the regular frame filter. Both paths share the audio and publication gates.
pub(super) fn try_sound_only(
    input: &Temporary,
    recipe: &Recut,
    info: &SourceInfo,
    ambience: &Ambience,
    stop: &AtomicBool,
) -> Option<(Temporary, TempAudio)> {
    if !info.simple_frames || !super::unchanged_pictures(&recipe.spans, info.frames) {
        return None;
    }
    let before = probe_h264_packets(&input.path().ok()?, info.fps, info.frames, stop)?;
    let (output, pcm) = render(input, recipe, ambience, info.frames, true, stop).ok()?;
    let after = probe_h264_packets(&output.path().ok()?, info.fps, info.frames, stop)?;
    (before == after).then_some((output, pcm))
}
