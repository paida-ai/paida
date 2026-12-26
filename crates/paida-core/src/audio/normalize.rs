//! Safe FFmpeg/FFprobe audio validation, PCM-16 WAV normalization, and deterministic peak bins.
use super::{
    AudioAsset, DEFAULT_PEAK_BINS, MAX_AUDIO_DURATION_MS, MAX_AUDIO_GENERATED_BYTES,
    MAX_AUDIO_INPUT_BYTES, MAX_AUDIO_PEAKS, MAX_AUDIO_RUNTIME, MAX_SAMPLE_RATE, MIN_SAMPLE_RATE,
    NORMALIZED_SAMPLE_RATE,
};
use crate::{
    media,
    project::{MEDIA, uid},
};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_PROBE_CHANNELS: u64 = 8;
// Slightly above 600s of 44.1 kHz stereo PCM-16 so over-long inputs are detected and rejected
// rather than silently truncated.
const FFMPEG_LIMIT_SECONDS: &str = "600.5";
const MAX_WAV_BYTES: u64 = 601 * NORMALIZED_SAMPLE_RATE as u64 * 2 * 2 + 65_536;

struct TempFile {
    path: PathBuf,
    keep: bool,
}

impl TempFile {
    fn new(path: PathBuf) -> Self {
        Self { path, keep: false }
    }
    fn persist(&mut self) {
        self.keep = true;
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

struct FormatSpec {
    ext: &'static str,
    demuxer: &'static str,
    whitelist: &'static str,
}

fn format_spec(extension: &str) -> Result<FormatSpec, String> {
    match extension.to_ascii_lowercase().as_str() {
        "wav" => Ok(FormatSpec {
            ext: "wav",
            demuxer: "wav",
            whitelist: "wav",
        }),
        "mp3" => Ok(FormatSpec {
            ext: "mp3",
            demuxer: "mp3",
            whitelist: "mp3",
        }),
        "m4a" => Ok(FormatSpec {
            ext: "m4a",
            demuxer: "mov",
            whitelist: "mov,mp4,m4a,3gp,3g2,mj2",
        }),
        "ogg" => Ok(FormatSpec {
            ext: "ogg",
            demuxer: "ogg",
            whitelist: "ogg",
        }),
        "flac" => Ok(FormatSpec {
            ext: "flac",
            demuxer: "flac",
            whitelist: "flac",
        }),
        "aac" => Ok(FormatSpec {
            ext: "aac",
            demuxer: "aac",
            whitelist: "aac",
        }),
        _ => Err("仅支持 WAV、MP3、M4A、OGG、FLAC 或 AAC 音频".into()),
    }
}

fn looks_like_playlist_or_url(header: &[u8]) -> bool {
    let trimmed = header
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map_or(&[][..], |idx| &header[idx..]);
    let head = String::from_utf8_lossy(&trimmed[..trimmed.len().min(64)]).to_ascii_lowercase();
    [
        "#extm3u",
        "ffconcat",
        "[playlist]",
        "<?xml",
        "<mpd",
        "<html",
        "<!doctype",
        "<svg",
        "rtsp://",
        "http://",
        "https://",
        "file://",
        "concat:",
    ]
    .iter()
    .any(|prefix| head.starts_with(prefix))
}

fn sniff_header(spec: &FormatSpec, header: &[u8]) -> Result<(), String> {
    if header.len() < 4 || looks_like_playlist_or_url(header) {
        return Err("无效或不支持的音频内容".into());
    }
    let ok = match spec.ext {
        "wav" => header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WAVE",
        "mp3" => {
            header.starts_with(b"ID3")
                || (header[0] == 0xFF && (header[1] & 0xE0) == 0xE0 && (header[1] & 0x06) != 0)
        }
        "m4a" => header.len() >= 8 && &header[4..8] == b"ftyp",
        "ogg" => header.starts_with(b"OggS"),
        "flac" => header.starts_with(b"fLaC"),
        "aac" => header.starts_with(b"ADIF") || (header[0] == 0xFF && (header[1] & 0xF6) == 0xF0),
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err("音频文件头与格式不匹配".into())
    }
}

fn check_stop(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err("已取消音频处理".into())
    } else {
        Ok(())
    }
}

fn ensure_media_dir(root: &Path) -> Result<PathBuf, String> {
    if root.as_os_str().is_empty() {
        return Err("无效的项目目录".into());
    }
    let canon_root = root.canonicalize().map_err(|_| "无效的项目目录")?;
    let mut current = canon_root.clone();
    for part in Path::new(MEDIA) {
        current.push(part);
        match fs::create_dir(&current) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("无法准备项目素材目录".into()),
        }
        let meta = current
            .symlink_metadata()
            .map_err(|_| "无法检查项目素材目录")?;
        if !meta.is_dir()
            || meta.is_symlink()
            || !current
                .canonicalize()
                .is_ok_and(|p| p.starts_with(&canon_root))
        {
            return Err("项目素材目录包含外部链接".into());
        }
    }
    Ok(current)
}

fn stage_bytes(media_dir: &Path, spec: &FormatSpec, bytes: &[u8]) -> Result<TempFile, String> {
    let path = media_dir.join(format!(".audio-in-{}.{}", uid(), spec.ext));
    let guard = TempFile::new(path.clone());
    let mut file = File::create_new(&path).map_err(|_| "无法创建音频临时文件")?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "音频临时写入失败")?;
    Ok(guard)
}

fn stage_local_file(
    media_dir: &Path,
    spec: &FormatSpec,
    source: &Path,
    stop: &AtomicBool,
) -> Result<TempFile, String> {
    let meta = source
        .symlink_metadata()
        .map_err(|_| "音频文件不存在或不可读")?;
    if !meta.is_file() || meta.is_symlink() {
        return Err("请选择普通本地音频文件".into());
    }
    if meta.len() == 0 || meta.len() > MAX_AUDIO_INPUT_BYTES {
        return Err("音频文件需在 128 MiB 以内且不能为空".into());
    }
    let mut reader = File::open(source).map_err(|_| "音频文件无法打开")?;
    let path = media_dir.join(format!(".audio-in-{}.{}", uid(), spec.ext));
    let guard = TempFile::new(path.clone());
    let mut out = File::create_new(&path).map_err(|_| "无法创建音频临时文件")?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    let mut header = Vec::with_capacity(64);
    loop {
        check_stop(stop)?;
        let n = reader.read(&mut buf).map_err(|_| "音频读取失败")?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_AUDIO_INPUT_BYTES {
            return Err("音频文件超过 128 MiB 限制".into());
        }
        if header.len() < 64 {
            let take = (64 - header.len()).min(n);
            header.extend_from_slice(&buf[..take]);
        }
        out.write_all(&buf[..n]).map_err(|_| "音频临时写入失败")?;
    }
    if total == 0 {
        return Err("音频文件为空".into());
    }
    sniff_header(spec, &header)?;
    out.sync_all().map_err(|_| "音频临时写入失败")?;
    Ok(guard)
}

fn probe_channels(input: &Path, spec: &FormatSpec, stop: &AtomicBool) -> Result<u8, String> {
    let mut cmd = Command::new(media::binary("ffprobe"));
    cmd.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        spec.whitelist,
        "-f",
        spec.demuxer,
    ]);
    if spec.demuxer == "mov" {
        cmd.args(["-enable_drefs", "0"]);
    }
    cmd.args([
        "-probesize",
        "5M",
        "-analyzeduration",
        "5M",
        "-show_entries",
        "stream=codec_type,codec_name,sample_rate,channels,duration:stream_disposition=attached_pic:format=format_name,duration",
        "-of",
        "json",
    ])
    .arg(input);
    let out = media::capture_bounded(&mut cmd, MAX_AUDIO_RUNTIME, Some(stop))?;
    let data: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|_| "无法解析音频元数据")?;
    let format_name = data["format"]["format_name"].as_str().unwrap_or_default();
    if format_name != spec.whitelist {
        return Err("音频容器与扩展名不匹配".into());
    }
    let streams = data["streams"].as_array().ok_or("没有有效的音频轨")?;
    // Reject real video tracks (e.g. renamed MP4 movies); allow embedded album cover art.
    if streams.iter().any(|s| {
        s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64().unwrap_or(0) != 1
    }) {
        return Err("音频文件不能包含视频轨".into());
    }
    let stream = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .ok_or("没有有效的音频轨")?;
    let channels = stream["channels"].as_u64().unwrap_or(0);
    if !(1..=MAX_PROBE_CHANNELS).contains(&channels) {
        return Err("音频声道数不受支持".into());
    }
    let sample_rate = stream["sample_rate"]
        .as_str()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sample_rate) {
        return Err("音频采样率不受支持".into());
    }
    let duration_s = stream["duration"]
        .as_str()
        .or_else(|| data["format"]["duration"].as_str())
        .and_then(|s| s.parse::<f64>().ok());
    if let Some(secs) = duration_s {
        if !secs.is_finite() || secs <= 0.0 {
            return Err("音频时长无效".into());
        }
        if secs > (MAX_AUDIO_DURATION_MS as f64 / 1000.0) + 0.5 {
            return Err("音频时长超过 10 分钟限制".into());
        }
    }
    Ok(if channels <= 1 { 1 } else { 2 })
}

fn transcode_to_wav(
    input: &Path,
    output: &Path,
    spec: &FormatSpec,
    channels: u8,
    stop: &AtomicBool,
) -> Result<(), String> {
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        spec.whitelist,
        "-f",
        spec.demuxer,
    ]);
    if spec.demuxer == "mov" {
        cmd.args(["-enable_drefs", "0"]);
    }
    let max_bytes_str = MAX_WAV_BYTES.to_string();
    let ch_str = channels.to_string();
    let sr_str = NORMALIZED_SAMPLE_RATE.to_string();
    cmd.args(["-probesize", "5M", "-analyzeduration", "5M", "-i"])
        .arg(input)
        .args([
            "-map",
            "0:a:0",
            "-vn",
            "-sn",
            "-dn",
            "-map_metadata",
            "-1",
            "-t",
            FFMPEG_LIMIT_SECONDS,
            "-fs",
            &max_bytes_str,
            "-ar",
            &sr_str,
            "-ac",
            &ch_str,
            "-c:a",
            "pcm_s16le",
            "-f",
            "wav",
            "-n",
        ])
        .arg(output);
    media::capture_bounded(&mut cmd, MAX_AUDIO_RUNTIME, Some(stop)).map(drop)
}

/// A validated, normalized project WAV. The handle is positioned at its first
/// sample, so consumers can freeze a bounded range without reopening the path.
pub(crate) struct NormalizedWav {
    file: File,
    pub(crate) duration_ms: u64,
    pub(crate) channels: u8,
    pub(crate) frames: u64,
}

impl NormalizedWav {
    pub(crate) fn prefix(
        mut self,
        frames: u64,
        expected_peaks: Option<&[u8]>,
    ) -> Result<Vec<u8>, String> {
        if frames > self.frames {
            return Err("音频时长不足以覆盖全部画面".into());
        }
        // The input is already limited to ten minutes of PCM16 mono/stereo.
        let mut samples = vec![0; frames as usize * usize::from(self.channels) * 2];
        self.file
            .read_exact(&mut samples)
            .map_err(|_| "无法读取音频采样")?;
        if let Some(expected) = expected_peaks.filter(|p| p.len() == DEFAULT_PEAK_BINS) {
            // Recheck the imported waveform where the selected range covers
            // complete bins. A partial final bin may still grow, never shrink.
            let mut actual = vec![0; expected.len()];
            update_peaks(&samples, self.channels, 0, self.frames, &mut actual);
            let filled = frames * expected.len() as u64;
            let complete = (filled / self.frames) as usize;
            let touched = filled.div_ceil(self.frames) as usize;
            for (idx, &peak) in actual.iter().enumerate().take(touched) {
                let peak = scale_peak(peak);
                if peak > expected[idx] || (idx < complete && peak != expected[idx]) {
                    return Err("环境声文件与导入波形不符，可能已替换，请重新导入".into());
                }
            }
        }
        Ok(samples)
    }
}

pub(crate) fn open_normalized_wav(path: &Path, stop: &AtomicBool) -> Result<NormalizedWav, String> {
    let meta = path.symlink_metadata().map_err(|_| "输出音频不可读")?;
    if !meta.is_file() || meta.is_symlink() {
        return Err("输出音频文件类型异常".into());
    }
    let file_len = meta.len();
    if !(44..=MAX_WAV_BYTES).contains(&file_len) {
        return Err("输出音频大小超出限制".into());
    }
    let mut file = File::open(path).map_err(|_| "无法读取输出音频")?;
    let mut riff = [0u8; 12];
    file.read_exact(&mut riff).map_err(|_| "输出 WAV 头损坏")?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Err("输出音频不是有效 WAV".into());
    }

    let mut pos = 12u64;
    let mut fmt_info: Option<(u16, u16, u32, u16, u16)> = None;
    let mut data_span: Option<(u64, u64)> = None;
    for _ in 0..1024 {
        check_stop(stop)?;
        if pos + 8 > file_len {
            break;
        }
        file.seek(SeekFrom::Start(pos))
            .map_err(|_| "无法读取 WAV 块")?;
        let mut hdr = [0u8; 8];
        file.read_exact(&mut hdr).map_err(|_| "WAV 块头损坏")?;
        let chunk_id = &hdr[0..4];
        let chunk_size = u64::from(u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]));
        let payload_start = pos.checked_add(8).ok_or("WAV 块偏移溢出")?;
        let payload_end = payload_start
            .checked_add(chunk_size)
            .ok_or("WAV 块长度溢出")?;
        if payload_end > file_len {
            return Err("WAV 块长度超出文件范围".into());
        }
        if chunk_id == b"fmt " {
            if chunk_size < 16 {
                return Err("WAV 格式块损坏".into());
            }
            let mut fmt = [0u8; 16];
            file.read_exact(&mut fmt)
                .map_err(|_| "WAV 格式块读取失败")?;
            let audio_format = u16::from_le_bytes([fmt[0], fmt[1]]);
            let channels = u16::from_le_bytes([fmt[2], fmt[3]]);
            let sample_rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
            let block_align = u16::from_le_bytes([fmt[12], fmt[13]]);
            let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
            fmt_info = Some((audio_format, channels, sample_rate, block_align, bits));
        } else if chunk_id == b"data" {
            data_span = Some((payload_start, chunk_size));
            break;
        }
        let padded = chunk_size
            .checked_add(chunk_size & 1)
            .ok_or("WAV 对齐溢出")?;
        pos = payload_start.checked_add(padded).ok_or("WAV 偏移溢出")?;
    }

    let (audio_format, channels, sample_rate, block_align, bits) =
        fmt_info.ok_or("输出 WAV 缺少格式块")?;
    let (data_start, data_len) = data_span.ok_or("输出 WAV 缺少音频数据")?;
    let expected_align = channels.saturating_mul(2);
    if audio_format != 1
        || bits != 16
        || !matches!(channels, 1 | 2)
        || sample_rate != NORMALIZED_SAMPLE_RATE
        || block_align != expected_align
        || data_len == 0
        || data_len % u64::from(block_align) != 0
    {
        return Err("输出 WAV 编码不符合规范".into());
    }
    let frames = data_len / u64::from(block_align);
    let duration_ms = ((u128::from(frames) * 1000 + u128::from(sample_rate) / 2)
        / u128::from(sample_rate))
    .max(1) as u64;
    if duration_ms > MAX_AUDIO_DURATION_MS {
        return Err("音频时长超过 10 分钟限制".into());
    }

    file.seek(SeekFrom::Start(data_start))
        .map_err(|_| "无法定位 WAV 采样数据")?;
    Ok(NormalizedWav {
        file,
        channels: channels as u8,
        duration_ms,
        frames,
    })
}

fn parse_wav_and_peaks(
    path: &Path,
    expected_channels: u8,
    bins: usize,
    stop: &AtomicBool,
) -> Result<(u64, u32, u8, Vec<u8>), String> {
    let NormalizedWav {
        mut file,
        duration_ms,
        channels,
        frames,
    } = open_normalized_wav(path, stop)?;
    if channels != expected_channels {
        return Err("输出 WAV 声道数与预期不一致".into());
    }
    let peak_bins = bins.clamp(1, MAX_AUDIO_PEAKS);
    let mut bin_max = vec![0u16; peak_bins];
    let frame_bytes = usize::from(channels) * 2;
    let buf_frames = (64 * 1024) / frame_bytes;
    let mut buf = vec![0u8; buf_frames * frame_bytes];
    let mut frame_index = 0u64;
    let mut remaining = frames * frame_bytes as u64;
    while remaining > 0 {
        check_stop(stop)?;
        let to_read = remaining.min(buf.len() as u64) as usize;
        let aligned = (to_read / frame_bytes) * frame_bytes;
        file.read_exact(&mut buf[..aligned])
            .map_err(|_| "WAV 采样读取失败")?;
        update_peaks(&buf[..aligned], channels, frame_index, frames, &mut bin_max);
        frame_index += (aligned / frame_bytes) as u64;
        remaining -= aligned as u64;
    }

    let peaks = if frames < peak_bins as u64 {
        // Deterministically map every output bin onto its nearest decoded frame.
        (0..peak_bins)
            .map(|b| {
                let src_idx = ((b as u128 * u128::from(frames)) / peak_bins as u128) as usize;
                let src_bin = ((src_idx as u128 * peak_bins as u128) / u128::from(frames)) as usize;
                scale_peak(bin_max[src_bin.min(peak_bins - 1)])
            })
            .collect()
    } else {
        bin_max.into_iter().map(scale_peak).collect()
    };
    Ok((duration_ms, NORMALIZED_SAMPLE_RATE, channels, peaks))
}

fn update_peaks(pcm: &[u8], channels: u8, offset: u64, total: u64, peaks: &mut [u16]) {
    let width = usize::from(channels) * 2;
    for (i, frame) in pcm.chunks_exact(width).enumerate() {
        let mut amp = i16::from_le_bytes([frame[0], frame[1]]).unsigned_abs();
        if channels == 2 {
            amp = amp.max(i16::from_le_bytes([frame[2], frame[3]]).unsigned_abs());
        }
        // 600 s × 44,100 Hz × 256 bins is safely within a u64.
        let bin = ((offset + i as u64) * peaks.len() as u64 / total) as usize;
        peaks[bin] = peaks[bin].max(amp);
    }
}

fn scale_peak(amp: u16) -> u8 {
    ((u32::from(amp) * 255 + 16_384) / 32_768).min(255) as u8
}

fn commit_wav(tmp: &mut TempFile, final_path: &Path) -> Result<(), String> {
    if final_path.symlink_metadata().is_ok() {
        return Err("音频资产路径已被占用".into());
    }
    if fs::hard_link(&tmp.path, final_path).is_ok() {
        let _ = fs::remove_file(&tmp.path);
        tmp.persist();
        Ok(())
    } else {
        fs::rename(&tmp.path, final_path).map_err(|_| "无法保存规范化音频".to_owned())?;
        tmp.persist();
        Ok(())
    }
}

fn normalize_staged(
    media_dir: &Path,
    staged_input: &TempFile,
    spec: &FormatSpec,
    asset_id: u64,
    stop: &AtomicBool,
) -> Result<AudioAsset, String> {
    check_stop(stop)?;
    let channels = probe_channels(&staged_input.path, spec, stop)?;
    check_stop(stop)?;
    let tmp_wav_path = media_dir.join(format!(".audio-{}-{}.part.wav", asset_id, uid()));
    let mut tmp_wav = TempFile::new(tmp_wav_path);
    transcode_to_wav(&staged_input.path, &tmp_wav.path, spec, channels, stop)?;
    check_stop(stop)?;
    let (duration_ms, sample_rate, out_channels, peaks) =
        parse_wav_and_peaks(&tmp_wav.path, channels, DEFAULT_PEAK_BINS, stop)?;
    check_stop(stop)?;

    let rel = Path::new(MEDIA).join(format!("audio-{asset_id}.wav"));
    let final_path = media_dir.join(format!("audio-{asset_id}.wav"));
    let mut asset = AudioAsset::new(asset_id, rel, duration_ms, peaks);
    asset.sample_rate = Some(sample_rate);
    asset.channels = Some(out_channels);
    if !asset.valid() {
        return Err("规范化音频元数据无效".into());
    }
    commit_wav(&mut tmp_wav, &final_path)?;
    if let Err(err) = check_stop(stop) {
        let _ = fs::remove_file(&final_path);
        return Err(err);
    }
    Ok(asset)
}

/// Validates and normalizes approved raw audio bytes into a portable PCM-16 mono/stereo `.wav`
/// inside `<root>/episodes/ep01/assets/`. Leaves no temporary or output files on error or cancel.
pub fn normalize_audio_bytes(
    root: &Path,
    extension: &str,
    bytes: &[u8],
    asset_id: u64,
    stop: &AtomicBool,
) -> Result<AudioAsset, String> {
    if asset_id == 0 {
        return Err("音频资产编号无效".into());
    }
    check_stop(stop)?;
    media::check_helpers()?;
    if bytes.is_empty() || bytes.len() > MAX_AUDIO_GENERATED_BYTES {
        return Err("音频数据需在 64 MiB 以内且不能为空".into());
    }
    let spec = format_spec(extension)?;
    sniff_header(&spec, &bytes[..bytes.len().min(64)])?;
    let media_dir = ensure_media_dir(root)?;
    let staged = stage_bytes(&media_dir, &spec, bytes)?;
    normalize_staged(&media_dir, &staged, &spec, asset_id, stop)
}

/// Validates and normalizes a local regular audio file into a portable PCM-16 mono/stereo `.wav`
/// inside `<root>/episodes/ep01/assets/`. Leaves no temporary or output files on error or cancel.
pub fn normalize_audio_file(
    root: &Path,
    source: &Path,
    asset_id: u64,
    stop: &AtomicBool,
) -> Result<AudioAsset, String> {
    if asset_id == 0 {
        return Err("音频资产编号无效".into());
    }
    check_stop(stop)?;
    media::check_helpers()?;
    let Some(raw) = source.to_str() else {
        return Err("音频路径无效".into());
    };
    if raw.is_empty()
        || raw.contains("://")
        || raw.chars().any(char::is_control)
        || raw.starts_with('-')
    {
        return Err("不支持外部地址或非法路径".into());
    }
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .ok_or("音频缺少有效的格式扩展名")?;
    let spec = format_spec(ext)?;
    let media_dir = ensure_media_dir(root)?;
    let staged = stage_local_file(&media_dir, &spec, source, stop)?;
    normalize_staged(&media_dir, &staged, &spec, asset_id, stop)
}
