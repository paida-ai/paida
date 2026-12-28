//! Shared H.264 access-unit packet hash verification for lossless video
//! stream copy (`video_recut` sound-only & `video_dialogue_mix`).
use crate::media;
use serde_json::Value;
use std::{
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// Decoder extradata digest and ordered H.264 packet SHA-256 digests.
/// Source and output may use different track timescales provided both represent
/// the exact same frame presentation clock starting at zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VideoPackets {
    pub decoder: String,
    pub packets: Vec<String>,
}

fn digest(value: &Value) -> Option<String> {
    let digits = value.as_str()?.strip_prefix("SHA256:")?;
    (digits.len() == 64 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| digits.to_owned())
}

pub(crate) fn probe_h264_packets(
    path: &Path,
    fps: u32,
    frames: u32,
    stop: &AtomicBool,
) -> Option<VideoPackets> {
    if stop.load(Ordering::Acquire) || fps == 0 || frames == 0 {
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
    let scale = stream["time_base"]
        .as_str()?
        .strip_prefix("1/")?
        .parse::<u32>()
        .ok()?;
    if scale == 0 || !scale.is_multiple_of(fps) {
        return None;
    }
    let tick = u64::from(scale / fps);
    let packets = data["packets"].as_array()?;
    if stream["duration_ts"] != tick * u64::from(frames) || packets.len() != frames as usize {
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
    Some(VideoPackets {
        decoder: digest(&stream["extradata_hash"])?,
        packets: hashes,
    })
}
