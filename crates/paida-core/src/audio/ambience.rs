//! Explicit, local room tone for a pre-vis export. Never pass a user-controlled
//! path, file metadata or an automatic list of linked audio inputs to FFmpeg.
use crate::{
    Session,
    audio::{AudioAsset, MAX_AUDIO_RUNTIME, NORMALIZED_SAMPLE_RATE, open_normalized_wav},
    canvas::{Id, Kind},
    media,
    project::{MEDIA, checked_subdir, uid},
    session::Result,
    stage::{check_safe_existing_file, read_bounded},
};
use paida_stage3d::BoundRef;
use std::{
    fmt,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::AtomicBool},
};

/// 25 ms windows catch a single click that would otherwise pass a whole-track
/// peak or RMS check. Test the mono fold-down after removing each window's DC.
fn check_coverage(pcm: &[u8], channels: u8) -> Result<()> {
    let stride = usize::from(channels) * 2;
    let frames = pcm.len() / stride;
    let windows = (frames * 40)
        .div_ceil(NORMALIZED_SAMPLE_RATE as usize)
        .max(4);
    let mut active = 0;
    let mut gap = 0;
    let mut longest_gap = 0;
    for i in 0..windows {
        let start = i * frames / windows;
        let end = (i + 1) * frames / windows;
        let mut sum = 0.0;
        let mut squares = 0.0;
        for frame in pcm[start * stride..end * stride].chunks_exact(stride) {
            let left = f64::from(i16::from_le_bytes([frame[0], frame[1]]));
            let mono = if channels == 2 {
                (left + f64::from(i16::from_le_bytes([frame[2], frame[3]]))) * 0.5
            } else {
                left
            };
            sum += mono;
            squares += mono * mono;
        }
        let n = (end - start) as f64;
        let variance = squares / n - (sum / n).powi(2);
        // −50 dBFS RMS in a window. This checks signal, not its semantics.
        if variance >= 32768.0_f64.powi(2) / 100_000.0 {
            active += 1;
            gap = 0;
        } else {
            gap += 1;
            longest_gap = longest_gap.max(gap);
        }
    }
    if active == 0 {
        return Err("环境声静音或电平过低，请选择有持续声音的项目音频".into());
    }
    if active * 5 < windows * 4 || longest_gap > 16 {
        return Err("环境声不连续，请选择能覆盖整段预演的音频".into());
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct Ambience {
    pub(crate) node_id: Id,
    pub(crate) asset_id: Id,
    source: PathBuf,
    channels: u8,
    samples: Arc<[u8]>,
}

impl fmt::Debug for Ambience {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ambience")
            .field("node_id", &self.node_id)
            .field("asset_id", &self.asset_id)
            .finish_non_exhaustive()
    }
}

fn audio_asset(s: &Session, id: Id) -> Result<&AudioAsset> {
    let node = s.node(id).map_err(|_| "环境声节点不存在或已移除")?;
    if node.kind != Kind::Audio {
        return Err("环境声必须选用当前画布的音频节点".into());
    }
    let asset = node.audio.as_ref().ok_or("环境声节点还没有音频")?;
    if !asset.valid() {
        return Err("环境声音频信息或项目路径无效，请重新导入".into());
    }
    Ok(asset)
}

fn samples(root: &Path, asset: &AudioAsset, frames: u64) -> Result<(u8, Vec<u8>)> {
    let path = check_safe_existing_file(root, &asset.file)
        .map_err(|_| "环境声路径不安全，不能使用外部链接")?
        .ok_or("环境声源文件缺失，请重新导入")?;
    let wav = open_normalized_wav(&path, &AtomicBool::new(false))
        .map_err(|_| "环境声文件损坏或已替换，请重新导入")?;
    if wav.duration_ms != asset.duration_ms
        || asset.channels.is_some_and(|n| n != wav.channels)
        || asset
            .sample_rate
            .is_some_and(|r| r != NORMALIZED_SAMPLE_RATE)
    {
        return Err("环境声与导入时的音频信息不一致，请重新选择".into());
    }
    if frames > wav.frames {
        let ms = (frames * 1000).div_ceil(u64::from(NORMALIZED_SAMPLE_RATE));
        return Err(format!("环境声时长不足，请选用至少 {ms} 毫秒的音频"));
    }
    Ok((wav.channels, wav.prefix(frames, Some(&asset.peaks))?))
}

impl Ambience {
    pub(crate) fn freeze(s: &Session, node_id: Id, pictures: u32, fps: u32) -> Result<Self> {
        let asset = audio_asset(s, node_id)?;
        // Frame ranges are inclusive. Never round to WAV metadata milliseconds,
        // pad/truncate the video with -shortest, repeat a sound or apply gain.
        let frames =
            (u64::from(pictures) * u64::from(NORMALIZED_SAMPLE_RATE)).div_ceil(u64::from(fps));
        let (channels, pcm) = samples(&s.root, asset, frames)?;
        check_coverage(&pcm, channels)?;
        Ok(Self {
            node_id,
            asset_id: asset.id,
            source: asset.file.clone(),
            channels,
            samples: pcm.into(),
        })
    }

    fn frames(&self) -> u64 {
        self.samples.len() as u64 / (u64::from(self.channels) * 2)
    }

    pub(crate) fn binding(&self) -> BoundRef {
        BoundRef {
            node_id: self.node_id,
            role: "ambience".into(),
            entity_id: format!("audio-{}", self.asset_id),
            label: "本地环境声".into(),
        }
    }

    /// A delete/undo/replacement while the background job ran must not wire
    /// an old soundtrack to a different asset at publication.
    pub(crate) fn check_source(&self, s: &Session) -> Result<()> {
        let asset = audio_asset(s, self.node_id)?;
        if asset.id != self.asset_id
            || asset.file != self.source
            || samples(&s.root, asset, self.frames())?.1 != self.samples.as_ref()
        {
            return Err("环境声在导出期间已替换，未写入预演，请重新确认".into());
        }
        Ok(())
    }

    /// FFmpeg already reads raw video from stdin. Supply only the approved
    /// PCM range as its second raw input, with no container metadata or paths.
    pub(crate) fn add_input(&self, root: &Path, cmd: &mut Command) -> Result<TempAudio> {
        let mut temp = TempAudio::new(root, "pcm")?;
        let mut file = File::create_new(&temp.path).map_err(|_| "无法准备预演环境声")?;
        temp.created = true;
        file.write_all(&self.samples)
            .map_err(|_| "无法写入预演环境声")?;
        drop(file);
        cmd.args([
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "s16le",
            "-f",
            "s16le",
        ])
        .arg("-ar")
        .arg(NORMALIZED_SAMPLE_RATE.to_string())
        .arg("-ac")
        .arg(self.channels.to_string())
        .arg("-i")
        .arg(&temp.path)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-map_metadata",
            "-1",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movie_timescale",
        ])
        .arg(NORMALIZED_SAMPLE_RATE.to_string());
        Ok(temp)
    }

    pub(crate) fn verify_track(
        &self,
        input: &TempAudio,
        movie: &Path,
        pictures: u32,
        stop: &AtomicBool,
    ) -> Result<()> {
        let actual = read_bounded(&input.local_file()?, self.samples.len())?;
        if actual != self.samples.as_ref() {
            return Err("导出期间的临时环境声有变，已停止写入".into());
        }
        drop(actual);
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
                "-show_entries",
                "stream=codec_type,codec_name,duration_ts,time_base,channels,nb_frames",
                "-of",
                "json",
            ])
            .arg(movie);
        let result = media::capture_bounded(&mut probe, MAX_AUDIO_RUNTIME, Some(stop))
            .map_err(|_| "无法校验预演音视频轨道")?;
        let data: serde_json::Value =
            serde_json::from_slice(&result.stdout).map_err(|_| "无法读取预演音视频轨道")?;
        let tracks = data["streams"].as_array().ok_or("预演文件缺少音视频轨道")?;
        let video = tracks
            .iter()
            .find(|s| s["codec_type"] == "video")
            .ok_or("预演缺少画面")?;
        let audio = tracks
            .iter()
            .find(|s| s["codec_type"] == "audio")
            .ok_or("预演缺少环境声")?;
        if tracks.len() != 2
            || video["nb_frames"].as_str().and_then(|n| n.parse().ok()) != Some(pictures)
            || audio["codec_name"] != "aac"
            || audio["channels"] != self.channels
            || audio["time_base"] != format!("1/{NORMALIZED_SAMPLE_RATE}")
            || audio["duration_ts"].as_u64() != Some(self.frames())
        {
            return Err("预演画面或环境声长度与导出范围不一致，未写入视频节点".into());
        }

        // Verify the decoded soundtrack too. AAC may contain a padded final
        // packet. Only the actual picture interval counts towards coverage.
        let mut decoded = TempAudio::new(&input.root, "wav")?;
        let mut cmd = Command::new(media::binary("ffmpeg"));
        cmd.args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-protocol_whitelist",
            "file",
            "-f",
            "mov",
            "-enable_drefs",
            "0",
            "-i",
        ])
        .arg(movie)
        .args([
            "-map",
            "0:a:0",
            "-map_metadata",
            "-1",
            "-f",
            "wav",
            "-c:a",
            "pcm_s16le",
            "-n",
            "-fs",
        ])
        .arg((self.samples.len() + 65536).to_string())
        .arg(&decoded.path);
        decoded.created = true;
        media::capture_bounded(&mut cmd, MAX_AUDIO_RUNTIME, Some(stop))
            .map_err(|_| "无法解码预演环境声，未写入视频节点")?;
        let wav = open_normalized_wav(&decoded.local_file()?, stop)?;
        if wav.channels != self.channels {
            return Err("预演环境声声道数量异常".into());
        }
        check_coverage(&wav.prefix(self.frames(), None)?, self.channels)
    }
}

pub(crate) struct TempAudio {
    root: PathBuf,
    path: PathBuf,
    created: bool,
}

impl TempAudio {
    fn new(root: &Path, ext: &str) -> Result<Self> {
        checked_subdir(root, Path::new(MEDIA)).map_err(|_| "项目素材目录不可用")?;
        let path = root
            .join(MEDIA)
            .join(format!(".stage-ambience-{}.part.{ext}", uid()));
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self {
                root: root.to_path_buf(),
                path,
                created: false,
            }),
            _ => Err("预演音频临时文件不可用".into()),
        }
    }

    fn local_file(&self) -> Result<PathBuf> {
        let rel = self
            .path
            .strip_prefix(&self.root)
            .map_err(|_| "临时音频路径越界")?;
        check_safe_existing_file(&self.root, rel)?.ok_or_else(|| "临时音频文件缺失".into())
    }
}

impl Drop for TempAudio {
    fn drop(&mut self) {
        if self.created
            && let Ok(path) = self.local_file()
        {
            let _ = fs::remove_file(path);
        }
    }
}
