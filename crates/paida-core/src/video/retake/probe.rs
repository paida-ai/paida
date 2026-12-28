//! Decode timestamps rather than trusting a saved duration or a nominal frame rate.
use super::*;
use serde_json::Value;
use std::{process::Command, time::Duration};

pub(super) fn mov(cmd: &mut Command, path: &Path) {
    // Rendering can decode the master and the insert concurrently.
    input(cmd, path, 2);
}

fn input(cmd: &mut Command, path: &Path, threads: usize) {
    cmd.args([
        "-protocol_whitelist",
        "file",
        "-f",
        "mov",
        "-enable_drefs",
        "0",
        "-max_pixels",
        "4194304",
        "-threads",
        &threads.to_string(),
        "-i",
    ])
    .arg(path);
}

fn bounded(path: &Path, options: &[&str], stop: &AtomicBool, limit: usize) -> Result<Value> {
    check(stop)?;
    let mut cmd = Command::new(media::binary("ffprobe"));
    cmd.args(["-v", "error"]).args(options);
    // The probe decodes one stream at a time. Keep complete frame checks
    // responsive on 1080p masters without letting FFprobe use every core.
    let threads = std::thread::available_parallelism().map_or(2, |cores| cores.get().min(6));
    input(&mut cmd, path, threads);
    let data = media::capture_with_limit(&mut cmd, Duration::from_secs(90), Some(stop), limit)
        .map_err(|_| "素材核验未完成，请检查视频是否完整")?;
    if !data.stderr.is_empty() {
        return Err("视频轨道有解码错误，请重新导入完整原片".into());
    }
    check(stop)?;
    serde_json::from_slice(&data.stdout).map_err(|_| "无法核对视频轨道信息".into())
}

pub(super) fn json(path: &Path, options: &[&str], stop: &AtomicBool) -> Result<Value> {
    bounded(path, options, stop, 1024 * 1024)
}

pub(super) fn number(v: &Value) -> Result<u32> {
    v.as_str()
        .and_then(|v| v.parse().ok())
        .or_else(|| v.as_u64()?.try_into().ok())
        .ok_or_else(|| "缺少可核对的视频数据".into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Video {
    pub fps: u32,
    pub frames: u32,
    pub has_audio: bool,
    pub width: u32,
    pub height: u32,
    pub clock: u32,
    pub b_frames: bool,
    pub sar: bool,
    pub matrix: Option<String>,
    pub transfer: Option<String>,
    pub primaries: Option<String>,
    pub full: bool,
    pub audio_rate: Option<u32>,
}

impl Video {
    pub fn matches_clip(&self, c: &Clip) -> Result<()> {
        if [self.width, self.height] != [c.width, c.height]
            || !c.duration.is_finite()
            || (c.duration - f64::from(self.frames) / f64::from(self.fps)).abs() > 0.15
        {
            return Err("文件画幅或时长与候选记录不符，请重新导入".into());
        }
        Ok(())
    }

    pub fn bind(&self, clip: &Clip, digest: String) -> RetakeSource {
        RetakeSource {
            fps: self.fps,
            frames: self.frames,
            has_audio: self.has_audio,
            take_id: clip.id,
            duration_bits: clip.duration.to_bits(),
            digest,
            verified: self.clone(),
        }
    }

    pub fn space(&self) -> &'static str {
        match self.matrix.as_deref() {
            Some("bt709") => "bt709",
            Some("smpte170m" | "bt470bg") => "bt601",
            _ if self.height <= 576 => "bt601",
            _ => "bt709",
        }
    }

    pub fn range(&self) -> &'static str {
        if self.full { "pc" } else { "tv" }
    }

    pub fn accepts(&self, other: &Video) -> bool {
        let compatible =
            |a: &Option<String>, b: &Option<String>| a.is_none() || b.is_none() || a == b;
        compatible(&self.primaries, &other.primaries) && compatible(&self.transfer, &other.transfer)
    }

    pub fn same_picture(&self, other: &Video) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.fps == other.fps
            && self.frames == other.frames
            && self.full == other.full
            && self.space() == other.space()
            && self.matrix == other.matrix
            && self.primaries == other.primaries
            && self.transfer == other.transfer
    }

    pub fn same_canvas(&self, other: &Video) -> bool {
        self.same_picture(other) && self.audio_rate == other.audio_rate
    }
}

fn limits(v: u32) -> bool {
    (32..=2048).contains(&v) && v.is_multiple_of(2)
}

fn color(v: &Value, key: &str, allowed: &[&str]) -> Result<Option<String>> {
    match v[key].as_str() {
        None | Some("unknown" | "unspecified") => Ok(None),
        Some(s) if allowed.contains(&s) => Ok(Some(s.to_owned())),
        _ => Err("请先把 HDR 或广色域素材转换为标准 SDR 视频".into()),
    }
}

fn parse_tracks(doc: &Value) -> Result<Video> {
    let streams = doc["streams"].as_array().ok_or("素材没有可识别的轨道")?;
    let track = |kind: &'static str| streams.iter().filter(move |s| s["codec_type"] == kind);
    let mut picture = track("video");
    let mut sound = track("audio");
    let v = picture.next().ok_or("素材缺少视频轨道")?;
    let audio = sound.next();
    if picture.next().is_some()
        || sound.next().is_some()
        || streams.len() != 1 + usize::from(audio.is_some())
    {
        return Err("局部重拍需要单条画面，至多一条 AAC 声音".into());
    }
    if v["codec_name"] != "h264"
        || v["codec_tag_string"] != "avc1"
        || !matches!(v["pix_fmt"].as_str(), Some("yuv420p" | "yuvj420p"))
        || v["disposition"]["attached_pic"] != 0
    {
        return Err("局部重拍需要 8 位 4:2:0 H.264 MP4".into());
    }
    if v["field_order"] != "progressive"
        || v["side_data_list"]
            .as_array()
            .is_some_and(|s| !s.is_empty())
        || !matches!(
            v["sample_aspect_ratio"].as_str(),
            None | Some("1:1" | "0:1" | "N/A")
        )
    {
        return Err("请先将旋转、交错或非方形像素的视频转为正向逐行画面".into());
    }
    let width = number(&v["width"])?;
    let height = number(&v["height"])?;
    if !limits(width) || !limits(height) {
        return Err("局部重拍宽高需为 32 至 2048 的偶数".into());
    }
    let frames = number(&v["nb_frames"])?;
    let fps = v["avg_frame_rate"]
        .as_str()
        .and_then(|s| s.strip_suffix("/1"))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| (12..=60).contains(n))
        .ok_or("局部重拍需要 12 至 60 的整数帧率")?;
    let clock = v["time_base"]
        .as_str()
        .and_then(|s| s.strip_prefix("1/"))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|v| *v > 0 && *v <= i32::MAX as u32 && *v % fps == 0)
        .ok_or("素材时间基准与帧率不符")?;
    if !(2..=MAX_FRAMES).contains(&frames)
        || v["start_pts"] != 0
        || v["duration_ts"] != u64::from(frames) * u64::from(clock / fps)
    {
        return Err("局部重拍需使用从零开始的 2 至 900 帧恒定帧率素材".into());
    }
    let audio_rate = if let Some(a) = audio {
        let rate = number(&a["sample_rate"])?;
        if a["codec_name"] != "aac"
            || !(1..=8).contains(&number(&a["channels"])?)
            || !(8000..=96000).contains(&rate)
            || a["start_pts"] != 0
            || number(&a["nb_frames"])? == 0
        {
            return Err("原声需为从零开始的单条 AAC 音轨".into());
        }
        Some(rate)
    } else {
        None
    };
    let sdr = &["bt709", "smpte170m", "bt470bg"];
    let primaries = color(v, "color_primaries", sdr)?;
    let transfer = color(v, "color_transfer", &["bt709", "smpte170m", "iec61966-2-1"])?;
    let matrix = color(v, "color_space", sdr)?;
    Ok(Video {
        fps,
        frames,
        has_audio: audio_rate.is_some(),
        width,
        height,
        clock,
        audio_rate,
        b_frames: number(&v["has_b_frames"])? != 0,
        sar: v["sample_aspect_ratio"] == "1:1",
        matrix,
        primaries,
        transfer,
        full: v["color_range"] == "pc" || v["pix_fmt"] == "yuvj420p",
    })
}

fn check_frames(s: &Video, v: &Value, decoded: &Value) -> Result<()> {
    let frames = decoded["frames"].as_array().ok_or("没有可逐帧检查的画面")?;
    if frames.len() != s.frames as usize {
        return Err("无法完整解码所选候选，请检查原始文件".into());
    }
    for (i, frame) in frames.iter().enumerate() {
        if frame["pts"] != i as u64 * u64::from(s.clock / s.fps)
            || frame["interlaced_frame"] != 0
            || frame["repeat_pict"] != 0
            || !matches!(frame["pict_type"].as_str(), Some("I" | "P" | "B"))
            || [
                "width",
                "height",
                "pix_fmt",
                "color_range",
                "color_space",
                "color_primaries",
                "color_transfer",
            ]
            .iter()
            .any(|k| frame[*k] != v[*k])
        {
            return Err("素材存在变帧率、画幅或色彩变化，不能准确按帧替换".into());
        }
    }
    Ok(())
}

pub(super) fn inspect(path: &Path, stop: &AtomicBool) -> Result<Video> {
    let doc = json(
        path,
        &[
            "-show_entries",
            concat!(
                "stream=codec_type,codec_name,codec_tag_string,nb_frames,duration_ts,avg_frame_rate,",
                "time_base,width,height,start_pts,pix_fmt,has_b_frames,sample_aspect_ratio,field_order,",
                "color_space,color_range,color_transfer,color_primaries,sample_rate,channels:",
                "stream_side_data=side_data_type:stream_disposition=attached_pic"
            ),
            "-of",
            "json",
        ],
        stop,
    )?;
    let video = parse_tracks(&doc)?;
    let decoded = json(
        path,
        &[
            "-select_streams",
            "v",
            "-read_intervals",
            "%+#901",
            "-show_entries",
            "frame=pts,pict_type,width,height,pix_fmt,color_range,color_space,color_primaries,color_transfer,repeat_pict,interlaced_frame",
            "-of",
            "json",
        ],
        stop,
    )?;
    let stream = doc["streams"]
        .as_array()
        .and_then(|items| items.iter().find(|s| s["codec_type"] == "video"))
        .ok_or("缺少视频轨道")?;
    check_frames(&video, stream, &decoded)?;
    Ok(video)
}

/// Include decoder configuration, AAC priming, per-packet timestamps, trailing
/// duration and compressed bytes. Equal audio length alone is not sufficient.
pub(super) fn sound(path: &Path, stop: &AtomicBool) -> Result<Value> {
    // Compact/CSV may split side data across lines, with field order varying
    // between FFprobe versions. Bind by key and compare packets in order.
    let data = bounded(
        path,
        &[
            "-select_streams",
            "a:0",
            "-read_intervals",
            "%+#16385",
            "-show_data_hash",
            "sha256",
            "-show_entries",
            concat!(
                "stream=codec_name,codec_tag_string,sample_rate,channels,nb_frames,start_pts,duration_ts,time_base,extradata_hash:",
                "packet=pts,dts,duration,data_hash:packet_side_data=skip_samples,discard_padding"
            ),
            "-of",
            "json=compact=1",
        ],
        stop,
        4 * 1024 * 1024,
    )?;
    let stream = &data["streams"][0];
    let packets = data["packets"].as_array().ok_or("无法读取 AAC 音轨")?;
    if stream["codec_name"] != "aac"
        || !(1..=16384).contains(&packets.len())
        || number(&stream["nb_frames"])? as usize != packets.len()
        || !stream["extradata_hash"].is_string()
        || !packets.iter().all(|p| {
            p["data_hash"].is_string()
                && p["pts"].is_i64()
                && p["dts"].is_i64()
                && p["duration"].is_u64()
        })
    {
        return Err("原声音轨不完整，未添加候选".into());
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn header() -> Value {
        json!({"streams":[{"codec_type":"video","codec_name":"h264","codec_tag_string":"avc1",
            "field_order":"progressive","start_pts":0,"has_b_frames":0,"duration_ts":1024,
            "time_base":"1/12288","avg_frame_rate":"24/1","nb_frames":"2","width":800,
            "height":448,"sample_aspect_ratio":"1:1","pix_fmt":"yuv420p",
            "color_range":"tv","color_space":"bt709","color_transfer":"bt709",
            "color_primaries":"bt709","disposition":{"attached_pic":0}}]})
    }

    #[test]
    fn refuse_display_rotation_hdr_interlacing_non_square_or_unbounded_inputs() {
        let header = header();
        let valid = parse_tracks(&header).unwrap();
        assert_eq!(valid.space(), "bt709");
        assert_eq!(valid.fps, 24);
        assert_eq!(valid.frames, 2);
        assert!(!valid.has_audio);
        for (key, bad) in [
            (
                "side_data_list",
                json!([{"side_data_type":"Display Matrix","rotation":90}]),
            ),
            ("color_transfer", json!("smpte2084")),
            ("color_transfer", json!("arib-std-b67")),
            ("color_space", json!("bt2020nc")),
            ("color_primaries", json!("bt2020")),
            ("field_order", json!("tt")),
            ("sample_aspect_ratio", json!("4:3")),
            ("width", json!(31)),
            ("width", json!(479)),
            ("height", json!(4096)),
            ("nb_frames", json!("901")),
            ("start_pts", json!(1)),
            ("avg_frame_rate", json!("24000/1001")),
            ("time_base", json!("1/0")),
            ("duration_ts", json!(1025)),
            ("codec_name", json!("mpeg2video")),
            ("pix_fmt", json!("yuv444p")),
            ("disposition", json!({"attached_pic":1})),
        ] {
            let mut row = header.clone();
            row["streams"][0][key] = bad;
            assert!(parse_tracks(&row).is_err(), "accepted {key}");
        }
        let mut multiple = header.clone();
        let streams = multiple["streams"].as_array_mut().unwrap();
        streams.push(streams[0].clone());
        assert!(parse_tracks(&multiple).is_err());
    }

    #[test]
    fn reject_changing_geometry_or_missing_and_mistimed_frames() {
        let header = header();
        let info = parse_tracks(&header).unwrap();
        let stream = &header["streams"][0];
        let mut initial = stream.clone();
        initial["pict_type"] = json!("I");
        initial["pts"] = json!(0);
        initial["interlaced_frame"] = json!(0);
        initial["repeat_pict"] = json!(0);
        let mut final_frame = initial.clone();
        final_frame["pict_type"] = json!("P");
        final_frame["pts"] = json!(512);
        let original = json!({"frames":[initial,final_frame]});
        check_frames(&info, stream, &original).unwrap();
        for (key, changed) in [
            ("pts", json!(511)),
            ("pts", json!(0)),
            ("width", json!(768)),
            ("interlaced_frame", json!(1)),
            ("repeat_pict", json!(2)),
            ("pix_fmt", json!("rgb24")),
            ("color_space", json!("smpte170m")),
        ] {
            let mut set = original.clone();
            set["frames"][1][key] = changed;
            assert!(check_frames(&info, stream, &set).is_err(), "{key}");
        }
        assert!(check_frames(&info, stream, &json!({"frames":[initial]})).is_err());
    }
}
