//! Packet-preserving splice for independent H.264 cut points. Never concatenate
//! original project filenames, shell text or user-supplied playlist contents.
use super::{
    files::{Scratch, Temp},
    probe::Video,
    *,
};
use serde_json::Value;
use std::path::Path;

struct Pictures {
    decoder: String,
    packets: Vec<String>,
    keyframes: Vec<bool>,
}

fn digest(v: &Value) -> Option<String> {
    let hex = v.as_str()?.strip_prefix("SHA256:")?;
    (hex.len() == 64 && hex.bytes().all(|v| v.is_ascii_hexdigit())).then(|| hex.to_owned())
}

fn pictures(path: &Path, info: &Video, count: u32, stop: &AtomicBool) -> Option<Pictures> {
    let data = probe::json(
        path,
        &[
            "-select_streams",
            "v:0",
            "-show_data_hash",
            "sha256",
            "-read_intervals",
            "%+#901",
            "-show_entries",
            concat!(
                "stream=codec_name,codec_tag_string,is_avc,nal_length_size,pix_fmt,",
                "has_b_frames,time_base,start_pts,duration_ts,extradata_hash:",
                "packet=pts,dts,duration,flags,data_hash:packet_side_data=side_data_type"
            ),
            "-of",
            "json",
        ],
        stop,
    )
    .ok()?;
    let [v] = data["streams"].as_array()?.as_slice() else {
        return None;
    };
    let step = info.clock / info.fps;
    let rows = data["packets"].as_array()?;
    if v["codec_name"] != "h264"
        || v["codec_tag_string"] != "avc1"
        || v["is_avc"] != "true"
        || v["nal_length_size"] != "4"
        || v["pix_fmt"] != "yuv420p"
        || v["has_b_frames"] != 0
        || v["time_base"] != format!("1/{}", info.clock)
        || v["start_pts"] != 0
        || v["duration_ts"] != u64::from(count) * u64::from(step)
        || rows.len() != count as usize
    {
        return None;
    }
    let mut table = Pictures {
        decoder: digest(&v["extradata_hash"])?,
        packets: Vec::with_capacity(rows.len()),
        keyframes: Vec::with_capacity(rows.len()),
    };
    for (i, p) in rows.iter().enumerate() {
        let flags = p["flags"].as_str()?;
        let pts = i as u64 * u64::from(step);
        if p["pts"] != pts
            || p["dts"] != pts
            || p["duration"] != step
            || !p["side_data_list"].is_null()
            || !flags.bytes().all(|b| matches!(b, b'K' | b'_'))
            || (i == 0 && !flags.contains('K'))
        {
            return None;
        }
        table.packets.push(digest(&p["data_hash"])?);
        table.keyframes.push(flags.contains('K'));
    }
    Some(table)
}

fn assemble_chunks(
    dir: &Scratch,
    input: &Temp,
    patch: &Temp,
    edit: &Retake,
    base: &Video,
    spliced_audio: Option<&Temp>,
    stop: &AtomicBool,
) -> Result<Temp> {
    // Remove audio and edit lists from the temporary picture copy to keep the
    // demuxer's seek decisions independent from AAC priming. Reattach exactly
    // one copy of the original audio only after picture assembly.
    let silent = dir.file("mp4")?;
    let mut mux = render::command();
    probe::mov(&mut mux, &input.path()?);
    mux.args([
        "-map",
        "0:v:0",
        "-c:v",
        "copy",
        "-an",
        "-map_metadata",
        "-1",
        "-map_metadata:s",
        "-1",
        "-map_chapters",
        "-1",
        "-video_track_timescale",
        &base.clock.to_string(),
    ]);
    render::run(&mut mux, &silent, stop)?;

    let original = silent.name_in(dir)?;
    let segment = patch.name_in(dir)?;
    // The concat demuxer compares DTS directly against microsecond bounds.
    // Rounding a non-integral outpoint up by even 1 us can include the
    // first discarded packet twice. Seek to the suffix from the other side.
    let micros = |frame: u32| u64::from(frame) * 1_000_000;
    let fps = u64::from(base.fps);
    let stamp = |ticks: u64| format!("{}.{:06}", ticks / 1_000_000, ticks % 1_000_000);
    let cut = micros(edit.start) / fps;
    let resume = micros(edit.end).div_ceil(fps);
    let mut plan = String::from("ffconcat version 1.0\n");
    if edit.start != 0 {
        let start = stamp(cut);
        plan.push_str(&format!(
            "file {original}\noutpoint {start}\nduration {start}\n"
        ));
    }
    let span = stamp(resume - cut);
    plan.push_str(&format!("file {segment}\nduration {span}\n"));
    if edit.end < base.frames {
        let end = stamp(resume);
        plan.push_str(&format!("file {original}\ninpoint {end}\n"));
    }
    let list = dir.file("ffconcat")?;
    list.write(plan.as_bytes())?;
    // Only generated basename entries inside our private scratch directory.
    // safe=1 forbids absolute paths, path traversal, nested protocols and
    // per-file options. auto_convert=0 preserves the original access units.
    // The concat demuxer resolves relative names against its input URL.
    // A verbatim Windows path contains a query separator; a project name
    // can contain a fragment separator. Neither belongs in that base URL.
    let mut cmd = render::concat_command(&dir.checked_dir()?)?;
    cmd.args([
        "-protocol_whitelist",
        "file",
        "-f",
        "concat",
        "-safe",
        "1",
        "-auto_convert",
        "0",
        "-i",
    ])
    .arg(list.name_in(dir)?);
    if let Some(pcm) = spliced_audio {
        render::add_spliced_audio_input(&mut cmd, pcm)?;
    } else {
        probe::mov(&mut cmd, &input.path()?);
    }
    cmd.args([
        "-map",
        "0:v:0",
        "-c:v",
        "copy",
        "-video_track_timescale",
        &base.clock.to_string(),
    ]);
    if spliced_audio.is_some() {
        render::map_spliced_audio(&mut cmd, 1);
    } else {
        render::map_audio(&mut cmd, base);
    }
    let output = dir.file("mp4")?;
    render::run(&mut cmd, &output, stop)?;
    Ok(output)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn try_copy(
    dir: &Scratch,
    input: &Temp,
    patch: &Temp,
    edit: &Retake,
    base: &Video,
    filter: &str,
    spliced_audio: Option<&Temp>,
    stop: &AtomicBool,
) -> Option<Temp> {
    if base.b_frames || base.full || (edit.start == 0 && edit.end == base.frames) {
        return None;
    }
    let (a, b) = (edit.start as usize, edit.end as usize);
    let before = pictures(&input.path().ok()?, base, base.frames, stop)?;
    if b < before.keyframes.len() && !before.keyframes[b] {
        return None;
    }
    let encoded = render::encode_insert(dir, patch, base, filter, stop).ok()?;
    let middle = pictures(&encoded.path().ok()?, base, edit.end - edit.start, stop)?;
    if before.decoder != middle.decoder {
        return None;
    }
    let output = assemble_chunks(dir, input, &encoded, edit, base, spliced_audio, stop).ok()?;
    let after = pictures(&output.path().ok()?, base, base.frames, stop)?;
    if after.decoder != before.decoder
        || after.packets[..a] != before.packets[..a]
        || after.packets[a..b] != middle.packets
        || after.packets[b..] != before.packets[b..]
    {
        return None;
    }
    Some(output)
}
