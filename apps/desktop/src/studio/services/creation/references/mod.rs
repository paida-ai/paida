//! Materialize an immutable local copy only after the user selects a source.
//! Video references carry pictures only. Normalization and all reads run away
//! from the draw thread. Nothing below issues a generation request.
mod view;
pub(super) use view::{picker, strip};

use super::*;
use paida_core::render;
use paida_generation::SlotKind;
use rune::Tx;
use std::{path::Path, sync::mpsc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio) enum RefKind {
    Image,
    Video,
    Audio,
}

impl RefKind {
    fn label(self) -> &'static str {
        match self {
            Self::Image => "图片",
            Self::Video => "视频",
            Self::Audio => "音频",
        }
    }

    fn hints(self) -> &'static [&'static str] {
        match self {
            Self::Image => &["角色", "场景", "构图"],
            Self::Video => &["动作", "运镜"],
            Self::Audio => &["音色", "环境"],
        }
    }

    fn slot(self) -> SlotKind {
        match self {
            Self::Image => SlotKind::Image,
            Self::Video => SlotKind::Video,
            Self::Audio => SlotKind::Audio,
        }
    }

    pub(super) fn mention(self, id: u64) -> String {
        match self {
            Self::Image => render::image_mention(id),
            Self::Video => render::video_mention(id),
            Self::Audio => render::audio_mention(id),
        }
    }
}

pub(in crate::studio::services::creation) struct Pending {
    role: CreatePopover,
    rx: Receiver<Result<Vec<RefItem>, String>>,
}

#[derive(Clone)]
struct Source {
    path: PathBuf,
    label: String,
    kind: RefKind,
    poster: Option<PathBuf>,
    project_root: Option<PathBuf>,
}

impl Source {
    fn load(self, id: u64, budget: usize) -> Result<RefItem, String> {
        let Self {
            path,
            label,
            kind,
            poster,
            project_root,
        } = self;
        let file = path
            .canonicalize()
            .map_err(|_| format!("无法读取{label}"))?;
        let mut poster = poster;
        if let Some(root) = project_root {
            let root = root.canonicalize().map_err(|_| "当前项目目录不可用")?;
            poster = poster
                .and_then(|p| p.canonicalize().ok())
                .filter(|p| p.starts_with(&root));
            if !file.starts_with(root) {
                return Err("画布素材路径必须位于当前项目目录内".into());
            }
        }
        if !file.is_file() {
            return Err("请先选择有效素材".into());
        }
        let bytes = match kind {
            RefKind::Image => {
                use std::io::Read;
                let mut bytes = Vec::new();
                fs::File::open(&file)
                    .and_then(|reader| reader.take(budget as u64 + 1).read_to_end(&mut bytes))
                    .map_err(|_| "无法读取图片")?;
                if bytes.len() > budget {
                    return Err("参考素材合计超过 96 MiB".into());
                }
                paida_generation::flow::validate_reference_image(&bytes)?;
                bytes
            }
            RefKind::Video => render::prepare_reference_video(&file)?,
            RefKind::Audio => render::prepare_reference_audio(&file)?,
        };
        if bytes.len() > budget {
            return Err("参考素材合计超过 96 MiB".into());
        }
        let preview = poster;
        Ok(RefItem {
            id,
            label,
            kind,
            hint: None,
            bytes: bytes.into(),
            preview,
        })
    }

    fn local(path: &Path, kind: RefKind) -> Self {
        let label = path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or(kind.label())
            .to_owned();
        Self {
            path: path.into(),
            kind,
            label,
            poster: None,
            project_root: None,
        }
    }

    fn history(item: &HistoryEntry) -> Option<Self> {
        let kind = if item.mode == CreateMode::Image {
            RefKind::Image
        } else {
            RefKind::Video
        };
        Some(Self {
            path: item.temp_path.clone()?,
            label: format!(
                "历史 #{} · {}",
                item.id,
                item.prompt.chars().take(17).collect::<String>()
            ),
            kind,
            poster: item.poster_path.clone(),
            project_root: None,
        })
    }

    fn canvas(s: &Studio, n: &crate::canvas::Node) -> Option<Self> {
        let root = &s.session.root;
        let (path, kind, poster) = if let Some(image) = &n.image {
            (image, RefKind::Image, None)
        } else if let Some(photo) = n.stage.as_ref().and_then(|stage| stage.poster.as_ref()) {
            (photo, RefKind::Image, None)
        } else if let Some(clip) = n.roll.main() {
            (&clip.file, RefKind::Video, Some(root.join(clip.poster())))
        } else if let Some(sound) = &n.audio {
            (&sound.file, RefKind::Audio, None)
        } else {
            return None;
        };
        Some(Self {
            path: root.join(path),
            kind,
            poster,
            project_root: Some(root.clone()),
            label: if n.stage.is_some() {
                format!("3D 封面 · {} #{}", n.title, n.id)
            } else {
                format!("{} #{}", n.title, n.id)
            },
        })
    }
}

fn available(s: &Studio, role: CreatePopover, kind: RefKind) -> usize {
    let cs = &s.gen_ui.creation;
    let Some((profile, m)) = resolve_selection(s) else {
        return 0;
    };
    if cs.keyframes() {
        if kind != RefKind::Image {
            return 0;
        }
        let allows = |cap| {
            if shot_ui::typed(profile, &m.id) {
                profile.supports_model_route(&m.id, cap)
            } else {
                m.capabilities.contains(&cap)
            }
        };
        return usize::from(match role {
            CreatePopover::Last => allows(Capability::FirstLastFrame),
            CreatePopover::First => {
                allows(Capability::ImageToVideo) || allows(Capability::FirstLastFrame)
            }
            _ => false,
        });
    }
    let used = cs.reference_count(kind);
    if shot_ui::typed(profile, &m.id) {
        let cap = if cs.mode == CreateMode::Image {
            Capability::Edit
        } else {
            Capability::ReferenceToVideo
        };
        let service_limit = match kind {
            RefKind::Image => profile
                .max_references
                .unwrap_or(16)
                .min(m.max_input_images.unwrap_or(16)),
            RefKind::Video => m.max_input_videos.unwrap_or(3).min(3),
            RefKind::Audio => 3,
        };
        return profile
            .model_slot_limit(&m.id, cap, kind.slot())
            .min(service_limit)
            .saturating_sub(used);
    }
    if kind != RefKind::Image {
        return 0;
    }
    let cap = if cs.mode == CreateMode::Image {
        Capability::Edit
    } else if m.capabilities.contains(&Capability::ReferenceToVideo) {
        Capability::ReferenceToVideo
    } else {
        Capability::ImageToVideo
    };
    if !m.capabilities.contains(&cap) {
        return 0;
    }
    let lim = MediaConstraints::build(profile, &m, cap, cs.dynamic_cache.get(profile, &m.id, cap));
    lim.max_inputs_for(
        cs.params.aspect_ratio.as_deref(),
        cs.params.resolution.as_deref(),
    )
    .saturating_sub(used)
}

fn load(s: &mut Studio, role: CreatePopover, inputs: Vec<Source>, tx: &mut Tx) {
    s.gen_ui.creation.popover = None;
    if inputs.is_empty() || s.gen_ui.creation.loading_reference.is_some() {
        return;
    }
    for kind in [RefKind::Image, RefKind::Video, RefKind::Audio] {
        let amount = inputs.iter().filter(|i| i.kind == kind).count();
        if amount > available(s, role, kind) {
            s.gen_ui.creation.error = Some(format!(
                "当前模型不支持更多{}，请调整素材或更换模型",
                kind.label()
            ));
            return;
        }
    }
    let cs = &mut s.gen_ui.creation;
    let mut budget = cs.remaining_bytes(role);
    let base = cs.next_id;
    cs.next_id += inputs.len() as u64;
    let (send, rx) = mpsc::channel();
    let wake = s.waker.clone();
    cs.loading_reference = Some(Pending { role, rx });
    cs.error = None;
    cs.handoff_note = Some("正在本机准备参考素材…".into());
    cs.invalidate_quote();
    std::thread::spawn(move || {
        let result = inputs
            .into_iter()
            .enumerate()
            .map(|(i, src)| {
                let loaded = src.load(base + i as u64, budget)?;
                budget -= loaded.bytes.len();
                Ok(loaded)
            })
            .collect();
        let _ = send.send(result);
        if let Some(w) = wake {
            w();
        }
    });
    tx.wake_after(Duration::from_millis(80));
    tx.instant();
}

pub(super) fn poll(s: &mut Studio, tx: Option<&mut Tx>) -> bool {
    let Some(pending) = s.gen_ui.creation.loading_reference.as_ref() else {
        return false;
    };
    let role = pending.role;
    let loaded = match pending.rx.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => {
            if let Some(tx) = tx {
                tx.wake_after(Duration::from_millis(80));
            }
            return false;
        }
        Err(mpsc::TryRecvError::Disconnected) => Err("未能准备参考素材".to_string()),
    };
    s.gen_ui.creation.loading_reference = None;
    s.gen_ui.creation.handoff_note = None;
    match loaded {
        Err(e) => s.gen_ui.creation.error = Some(e),
        Ok(items) => {
            if items.iter().map(|r| r.bytes.len()).sum::<usize>()
                > s.gen_ui.creation.remaining_bytes(role)
            {
                s.gen_ui.creation.error = Some("参考素材合计超过 96 MiB".into());
                return true;
            }
            for kind in [RefKind::Image, RefKind::Video, RefKind::Audio] {
                if items.iter().filter(|r| r.kind == kind).count() > available(s, role, kind) {
                    s.gen_ui.creation.error = Some("素材槽已变更，请重新选择".into());
                    return true;
                }
            }
            let cs = &mut s.gen_ui.creation;
            match role {
                CreatePopover::First => cs.refs = items,
                CreatePopover::Last => cs.last_frame = items.into_iter().next(),
                _ => {
                    for item in items {
                        if role == CreatePopover::Mentions && !cs.replaces_placeholder(item.kind) {
                            cs.insert_mention(&item);
                        }
                        cs.refs.push(item);
                    }
                }
            }
            s.on_creation_refs_changed();
            if let Some(tx) = tx {
                tx.focus("create-prompt", false);
            }
        }
    }
    true
}

impl CreationState {
    fn remaining_bytes(&self, role: CreatePopover) -> usize {
        let mut left = 96usize * 1024 * 1024;
        if role != CreatePopover::First {
            for item in &self.refs {
                left = left.saturating_sub(item.bytes.len());
            }
        }
        if role != CreatePopover::Last
            && let Some(last) = &self.last_frame
        {
            left = left.saturating_sub(last.bytes.len());
        }
        left
    }
    fn insert_mention(&mut self, r: &RefItem) {
        let mut text = r.kind.mention(r.id);
        if let Some(hint) = r.hint {
            text = format!("{hint}参考 {text}");
        }
        let key = match r.kind {
            RefKind::Image => "picture",
            RefKind::Video => "video",
            RefKind::Audio => "audio",
        };
        self.prompt.insert_pill(format!("{key}-{}", r.id), &text);
    }

    pub(super) fn reorder(&mut self, id: u64, forward: bool) {
        let Some(i) = self.refs.iter().position(|r| r.id == id) else {
            return;
        };
        if self.keyframes() {
            return;
        }
        let same = |r: &RefItem| r.kind == self.refs[i].kind;
        let other = if forward {
            self.refs[i + 1..].iter().position(same).map(|p| i + p + 1)
        } else {
            self.refs[..i].iter().rposition(same)
        };
        if let Some(j) = other {
            self.refs.swap(i, j);
            self.invalidate_quote();
        }
    }

    pub(super) fn swap_frames(&mut self) {
        if self.keyframes()
            && self.refs.len() == 1
            && let Some(last) = &mut self.last_frame
        {
            std::mem::swap(&mut self.refs[0], last);
            self.invalidate_quote();
        }
    }
}

/// Use the intended video draft when possible. With no existing draft choose
/// a compatible model once, preferring the current provider. Never replace an
/// explicitly chosen video model with an unrelated fallback.
pub(super) fn reuse_result(s: &mut Studio, id: u64, role: CreatePopover, tx: &mut Tx) {
    let Some(src) = s
        .gen_ui
        .creation
        .history
        .iter()
        .find(|h| h.id == id)
        .and_then(Source::history)
    else {
        return;
    };
    let mode = if matches!(role, CreatePopover::First | CreatePopover::Last) {
        VideoMode::FirstLastFrame
    } else {
        VideoMode::Reference
    };
    let preferred = s.gen_ui.creation.selected_service_id.clone();
    s.open_creation(CreateMode::Video);
    if s.gen_ui.creation.mode != CreateMode::Video {
        return;
    }
    s.choose_video_mode(mode);
    let cs = &s.gen_ui.creation;
    if !cs.model_chosen
        && cs.refs.is_empty()
        && cs.last_frame.is_none()
        && cs.prompt.text.is_empty()
    {
        let cap = match role {
            CreatePopover::First => Capability::ImageToVideo,
            CreatePopover::Last => Capability::FirstLastFrame,
            _ => Capability::ReferenceToVideo,
        };
        let best = s
            .session
            .services
            .profiles()
            .iter()
            .filter(|p| p.enabled)
            .flat_map(|p| p.effective_models().into_iter().map(move |m| (p, m)))
            .filter(|(p, m)| {
                let cap = if role == CreatePopover::First
                    && !m.capabilities.contains(&Capability::ImageToVideo)
                {
                    Capability::FirstLastFrame
                } else {
                    cap
                };
                m.capabilities.contains(&cap)
                    && (!shot_ui::typed(p, &m.id)
                        || (p.supports_model_route(&m.id, cap)
                            && (mode == VideoMode::FirstLastFrame
                                || p.model_slot_limit(&m.id, cap, src.kind.slot()) > 0)))
            })
            .max_by_key(|(p, m)| {
                (
                    preferred.as_deref() == Some(p.id.as_str()),
                    shot_ui::typed(p, &m.id),
                    m.capabilities.contains(&cap),
                )
            })
            .map(|(p, m)| (p.id.clone(), m.id));
        if let Some((sid, mid)) = best {
            s.select_creation_model(sid, mid);
        }
    }
    s.gen_ui.creation.selected_history = None;
    load(s, role, vec![src], tx);
}
