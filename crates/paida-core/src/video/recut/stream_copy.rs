//! Preserve exact H.264 access units for a soundtrack-only edit. Every check
//! uses the frozen MP4, never its filename, prompt, player proxy or prior receipt.
use super::{Ambience, Recut, SourceInfo, TempAudio, Temporary, render};
use crate::media;
use serde_json::Value;
use std::{
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// A decoder configuration and ordered payload hashes. Source and destination
/// can have different track timescales, but must describe the same exact clock.
#[derive(PartialEq, Eq)]
struct Pictures {
    decoder: String,
    packets: Vec<String>,
}

fn digest(value: &Value) -> Option<String> {
    let digits = value.as_str()?.strip_prefix("SHA256:")?;
    (digits.len() == 64 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| digits.to_owned())
}

fn pictures(path: &Path, info: &SourceInfo, stop: &AtomicBool) -> Option<Pictures> {
    if stop.load(Ordering::Acquire) {
        return None;
    }
    let mut probe = Command::new(media::binary("ffprobe"));
    probe
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-f",
            "mov",
            "-enable_drefs",
            "0",
            "-select_streams",
            "v",
            "-read_intervals",
            "%+#901",
            "-show_data_hash",
            "sha256",
            "-show_entries",
            concat!(
                "format=start_time:",
                "stream=codec_name,codec_tag_string,is_avc,nal_length_size,pix_fmt,field_order,",
                "has_b_frames,time_base,start_pts,duration_ts,extradata_hash:",
                "stream_disposition=attached_pic:stream_side_data=side_data_type:",
                "packet=pts,dts,duration,flags,data_hash:packet_side_data=side_data_type",
            ),
            "-of",
            "json",
        ])
        .arg(path);
    let output = media::capture_bounded(&mut probe, Duration::from_secs(30), Some(stop)).ok()?;
    if !output.stderr.is_empty() {
        return None;
    }
    let data: Value = serde_json::from_slice(&output.stdout).ok()?;
    let [stream] = data["streams"].as_array()?.as_slice() else {
        return None;
    };
    if !matches!(
        data["format"]["start_time"].as_str(),
        Some("0.000000" | "0")
    ) || stream["codec_name"] != "h264"
        || stream["codec_tag_string"] != "avc1"
        || stream["is_avc"] != "true"
        || stream["nal_length_size"] != "4"
        || stream["pix_fmt"] != "yuv420p"
        || stream["field_order"] != "progressive"
        || stream["has_b_frames"] != 0
        || stream["start_pts"] != 0
        || stream["disposition"]["attached_pic"] != 0
        || !stream["side_data_list"].is_null()
    {
        return None;
    }
    // Reject edit lists and offsets that would advance or delay the picture
    // relative to sample zero, including differences hidden by decimal rounding.
    let scale = stream["time_base"]
        .as_str()?
        .strip_prefix("1/")?
        .parse::<u32>()
        .ok()?;
    if scale == 0 || !scale.is_multiple_of(info.fps) {
        return None;
    }
    let tick = u64::from(scale / info.fps);
    let packets = data["packets"].as_array()?;
    if stream["duration_ts"] != tick * u64::from(info.frames)
        || packets.len() != info.frames as usize
    {
        return None;
    }
    let mut hashes = Vec::with_capacity(packets.len());
    for (i, packet) in packets.iter().enumerate() {
        let flags = packet["flags"].as_str()?;
        let at = tick * i as u64;
        if packet["pts"] != at
            || packet["dts"] != at
            || packet["duration"] != tick
            || !packet["side_data_list"].is_null()
            || (i == 0 && !flags.contains('K'))
            || !flags.bytes().all(|b| matches!(b, b'K' | b'_'))
        {
            return None;
        }
        hashes.push(digest(&packet["data_hash"])?);
    }
    Some(Pictures {
        decoder: digest(&stream["extradata_hash"])?,
        packets: hashes,
    })
}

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
    let before = pictures(&input.path().ok()?, info, stop)?;
    let (output, pcm) = render(input, recipe, ambience, info.frames, true, stop).ok()?;
    let after = pictures(&output.path().ok()?, info, stop)?;
    (before == after).then_some((output, pcm))
}
