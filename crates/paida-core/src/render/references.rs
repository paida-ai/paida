//! Only explicit references cross the generation boundary. Video sends a
//! silent visual track. Sound must be picked independently as a WAV reference.
//! Both preflight and the task worker use the exact same normalized bytes.
use super::{Options, Session};
use crate::{
    audio::normalize_audio_file,
    canvas::{Id, Kind, Node},
    generation::{WorkflowPlan, flow},
    media,
    project::uid,
    session::Result,
    stage::{check_safe_existing_file, read_bounded},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};

pub(super) const MAX_BYTES: usize = 96 * 1024 * 1024;

/// Safe, reproducible metadata for the project and its recovery journal.
/// No graph, local prompt expansions, upload paths or service credentials.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowTrace {
    pub plan: WorkflowPlan,
    /// The actual result remembers its effective values, but an editable
    /// draft must not turn inherited values into permanent overrides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested: Option<super::ShotParameters>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub source_fingerprints: BTreeMap<Id, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub video_reference_ids: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_reference_ids: Vec<Id>,
}

impl WorkflowTrace {
    pub(crate) fn is_motion_or_sound(&self, id: Id) -> bool {
        self.video_reference_ids.contains(&id) || self.audio_reference_ids.contains(&id)
    }
}

fn selected_digest(node: &Node, video: bool, digest: &str) -> Option<String> {
    let choice = if video {
        node.roll.main()?.id
    } else {
        node.audio.as_ref()?.id
    };
    Some(format!("{choice}:{digest}"))
}

impl super::Origin {
    pub(crate) fn source_matches(&self, node: &Node, root: &Path, path: &Path) -> bool {
        if let Some(binding) = &self.workflow {
            if let Some(expected) = binding.source_fingerprints.get(&node.id) {
                let Some(file) = check_safe_existing_file(root, path).ok().flatten() else {
                    return false;
                };
                let Ok(bytes) = super::probe::digest(&file, 512 * 1024 * 1024) else {
                    return false;
                };
                let hash = format!("{:x}", sha2::digest::Output::<Sha256>::from(bytes));
                let actual = if binding.is_motion_or_sound(node.id) {
                    selected_digest(node, binding.video_reference_ids.contains(&node.id), &hash)
                } else {
                    Some(hash)
                };
                if actual.as_ref() != Some(expected) {
                    return false;
                }
            }
            if binding.video_reference_ids.contains(&node.id) {
                return node.kind == Kind::Video
                    && node.roll.main().is_some_and(|c| c.file == path);
            }
            if binding.audio_reference_ids.contains(&node.id) {
                return node.kind == Kind::Audio
                    && node.audio.as_ref().is_some_and(|a| a.file == path);
            }
        }
        super::reference_image(node).as_deref() == Some(path)
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("paida-reference-{}", uid()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path).map_err(|_| "无法准备参考素材目录")?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn regular_file(path: &Path, limit: u64) -> Result<PathBuf> {
    let meta = fs::symlink_metadata(path).map_err(|_| "找不到参考素材")?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > limit {
        return Err("参考素材不是普通文件、内容为空或超过大小上限".into());
    }
    fs::canonicalize(path).map_err(|_| "无法读取参考素材".into())
}

/// Convert one local file to a deterministic silent MP4, with no subtitle,
/// data, audio, chapters or source metadata. Never shorten a reference.
pub fn prepare_reference_video(path: &Path) -> Result<Vec<u8>> {
    let path = regular_file(path, 512 * 1024 * 1024)?;
    let ext = path
        .extension()
        .and_then(|p| p.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mov = match ext.as_str() {
        "mov" | "mp4" | "m4v" => true,
        "webm" | "mkv" => false,
        _ => return Err("视频参考请选择 MP4、MOV、MKV 或 WebM 文件".into()),
    };
    media::check_helpers()?;
    let temp = Scratch::new()?;
    let file = temp.0.join("reference.mp4");
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-n",
        "-xerror",
        "-max_alloc",
        "268435456",
        "-threads",
        "2",
        "-protocol_whitelist",
        "file",
    ]);
    if mov {
        cmd.args([
            "-format_whitelist",
            "mov,mp4,m4a,3gp,3g2,mj2",
            "-f",
            "mov",
            "-enable_drefs",
            "0",
            "-use_absolute_path",
            "0",
        ]);
    } else {
        cmd.args(["-format_whitelist", "matroska,webm", "-f", "matroska"]);
    }
    cmd.arg("-i").arg(path).args(["-map","0:V:0","-an","-sn","-dn","-map_metadata","-1",
        "-map_chapters","-1","-vf",
        "fps=24,scale=w='min(iw,1920)':h='min(ih,1920)':force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1",
        "-c:v","libx264","-preset","veryfast","-crf","16","-bf","0","-threads","2",
        "-pix_fmt","yuv420p","-movflags","+faststart","-fs"])
        .arg((MAX_BYTES+1).to_string()).arg(&file);
    let result = media::capture_bounded(&mut cmd, Duration::from_secs(100), None)?;
    if !result.status.success() {
        return Err("无法读取视频画面，请检查格式、时长和分辨率".into());
    }
    let bytes = read_bounded(&file, MAX_BYTES).map_err(|_| "参考视频超过 96 MiB，请先裁剪")?;
    flow::validate_reference_video(&bytes, false)?;
    Ok(bytes)
}

/// Reuse the host's bounded, format-specific audio importer. Its random
/// temporary filenames never enter the project, the payload or the receipt.
pub fn prepare_reference_audio(path: &Path) -> Result<Vec<u8>> {
    let path = regular_file(path, 64 * 1024 * 1024)?;
    let temp = Scratch::new()?;
    let normalized = normalize_audio_file(&temp.0, &path, uid(), &AtomicBool::new(false))?;
    let bytes = read_bounded(&temp.0.join(normalized.file), 64 * 1024 * 1024)?;
    flow::validate_reference_audio(&bytes)?;
    Ok(bytes)
}

#[derive(Default)]
pub(crate) struct MediaSelection {
    pub source_fingerprints: BTreeMap<Id, String>,
    pub paths: Vec<(Id, PathBuf)>,
    pub images: Vec<Vec<u8>>,
    pub first_frame: Option<Vec<u8>>,
    pub last_frame: Option<Vec<u8>>,
    pub videos: Vec<Vec<u8>>,
    pub audios: Vec<Vec<u8>>,
}

impl MediaSelection {
    pub fn bytes(&self) -> usize {
        self.videos
            .iter()
            .chain(&self.audios)
            .chain(self.first_frame.iter())
            .chain(self.last_frame.iter())
            .map(Vec::len)
            .sum()
    }
}

impl Session {
    pub(super) fn workflow_assets(
        &self,
        options: &Options,
        originals: &[(Id, PathBuf)],
        first_frame: Option<&(Id, PathBuf)>,
        last_frame: Option<&(Id, PathBuf)>,
    ) -> Result<MediaSelection> {
        let mut selected = MediaSelection::default();
        let mut left = MAX_BYTES;
        for (id, rel) in originals {
            let path = check_safe_existing_file(&self.root, rel)?.ok_or("参考图片缺失")?;
            let bytes =
                read_bounded(&path, left).map_err(|_| "参考图不可读或参考素材合计超过 96 MiB")?;
            flow::validate_reference_image(&bytes)?;
            left -= bytes.len();
            selected
                .source_fingerprints
                .insert(*id, format!("{:x}", Sha256::digest(&bytes)));
            selected.images.push(bytes);
        }
        if let Some((id, rel)) = first_frame {
            let path = check_safe_existing_file(&self.root, rel)?.ok_or("起幅锚点图片缺失")?;
            let bytes = read_bounded(&path, left)
                .map_err(|_| "起幅锚点图片不可读或参考素材合计超过 96 MiB")?;
            flow::validate_reference_image(&bytes)?;
            left -= bytes.len();
            selected
                .source_fingerprints
                .insert(*id, format!("{:x}", Sha256::digest(&bytes)));
            selected.first_frame = Some(bytes);
        }
        if let Some((id, rel)) = last_frame {
            let path = check_safe_existing_file(&self.root, rel)?.ok_or("收幅锚点图片缺失")?;
            let bytes = read_bounded(&path, left)
                .map_err(|_| "收幅锚点图片不可读或参考素材合计超过 96 MiB")?;
            flow::validate_reference_image(&bytes)?;
            left -= bytes.len();
            selected
                .source_fingerprints
                .insert(*id, format!("{:x}", Sha256::digest(&bytes)));
            selected.last_frame = Some(bytes);
        }
        for (ids, is_video) in [
            (&options.video_reference_ids, true),
            (&options.audio_reference_ids, false),
        ] {
            for &id in ids {
                let n = self.node(id)?;
                let rel = if is_video {
                    &n.roll.main().ok_or("请先选择视频的主候选")?.file
                } else {
                    &n.audio.as_ref().ok_or("请选择已有内容的音频")?.file
                };
                let path = check_safe_existing_file(&self.root, rel)?.ok_or("参考素材已丢失")?;
                let (bytes, digest) = self.reference_cache.normalized(&path, is_video)?;
                let fingerprint =
                    selected_digest(n, is_video, &digest).ok_or("引用素材的当前候选已改变")?;
                selected.source_fingerprints.insert(id, fingerprint);
                left = left
                    .checked_sub(bytes.len())
                    .ok_or("参考素材合计超过 96 MiB")?;
                selected.paths.push((id, rel.clone()));
                if is_video {
                    selected.videos.push(bytes)
                } else {
                    selected.audios.push(bytes)
                }
            }
        }
        Ok(selected)
    }
}

impl super::Plan {
    pub(crate) fn sources(&self) -> impl Iterator<Item = &(Id, PathBuf)> {
        self.originals
            .iter()
            .chain(self.first_frame.iter())
            .chain(self.last_frame.iter())
            .chain(&self.assets.paths)
    }

    pub(crate) fn trace(&self) -> Option<WorkflowTrace> {
        Some(WorkflowTrace {
            requested: Some(self.requested.clone()),
            plan: self.workflow.clone()?,
            source_fingerprints: self.assets.source_fingerprints.clone(),
            video_reference_ids: self.options.video_reference_ids.clone(),
            audio_reference_ids: self.options.audio_reference_ids.clone(),
        })
    }
}
