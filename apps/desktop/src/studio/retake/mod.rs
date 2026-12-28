//! A frame range belongs to one exact take. Preparation adds a normal
//! editable shot on the canvas. Rendering only adds an unselected candidate.
mod controller;
mod exit;
mod recall;
pub(super) use recall::SourceCache;
#[cfg(test)]
mod tests;
mod view;
pub(super) use view::draw as view;

use super::*;
use paida_core::{
    retake_plan::{PrepareRetake, RetakeLink},
    video::{Retake, RetakeAudioMode, RetakeFit, RetakeSource, probe_retake_cached},
};
use paida_service::Operation;
use rune::TextEdit;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};

/// Keep the source node visible when two shots cover the same range.
/// Preserve the authored title in the project and every external API.
pub(super) fn node_label(n: &paida_core::canvas::Node) -> std::borrow::Cow<'_, str> {
    if n.kind != Kind::Video || n.retake_plan.is_none() {
        return std::borrow::Cow::Borrowed(&n.title);
    }
    std::borrow::Cow::Owned(format!("#{}  {}", n.id, n.title))
}

struct Probe {
    stop: Arc<AtomicBool>,
    answers: Receiver<(Result<RetakeSource, String>, Vec<bool>)>,
}
fn probe_keyframes(root: &std::path::Path, clip: &Clip, stop: &AtomicBool) -> Vec<bool> {
    if stop.load(Ordering::Acquire) {
        return Vec::new();
    }
    let path = root.join(&clip.file);
    let mut cmd = std::process::Command::new(paida_core::media::binary("ffprobe"));
    cmd.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        "mov",
        "-enable_drefs",
        "0",
        "-select_streams",
        "v:0",
        "-read_intervals",
        "%+#901",
        "-show_entries",
        "packet=flags",
        "-of",
        "csv=p=0",
    ])
    .arg(&path);
    let Ok(out) = paida_core::media::capture_bounded(&mut cmd, Duration::from_secs(15), Some(stop))
    else {
        return Vec::new();
    };
    if !out.stderr.is_empty() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().contains('K'))
        .collect()
}
impl Probe {
    fn start(root: PathBuf, clip: Clip, hint: Option<RetakeSource>) -> Self {
        let (send, answers) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::spawn(move || {
            let res = probe_retake_cached(&root, &clip, &flag, hint.as_ref());
            let kfs = if res.is_ok() {
                probe_keyframes(&root, &clip, &flag)
            } else {
                Vec::new()
            };
            let _ = send.send((res, kfs));
        });
        Self { stop, answers }
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Show inclusive positions in the editor. Translate the last index once,
/// when constructing a half-open request.
struct Ends {
    first: TextEdit,
    last: TextEdit,
}
impl Ends {
    fn new(start: u32, end: u32) -> Self {
        Self {
            first: TextEdit::new(&start.to_string()),
            last: TextEdit::new(&end.saturating_sub(1).to_string()),
        }
    }
    fn span(&self, n: u32) -> Result<(u32, u32), String> {
        let frame = |v: &TextEdit| {
            v.text
                .trim()
                .parse::<u32>()
                .map_err(|_| "请输入有效的整数帧号".to_string())
        };
        let a = frame(&self.first)?;
        let b = frame(&self.last)?;
        if a >= b || b >= n {
            return Err(format!(
                "帧号范围为 0–{}，末帧需晚于起帧",
                n.saturating_sub(1)
            ));
        }
        Ok((a, b + 1))
    }
}

struct Take {
    target: Target,
    clip: Clip,
    marks: Ends,
    info: Option<RetakeSource>,
    keyframes: Vec<bool>,
    probe: Option<Probe>,
    error: Option<String>,
}
impl Take {
    fn new(s: &Studio, target: Target) -> Option<Self> {
        let node = s.board.get(target.node)?;
        if node.kind != Kind::Video {
            return None;
        }
        let clip = node.roll.clip(target.take)?.clone();
        let probe = Probe::start(
            s.session.root.clone(),
            clip.clone(),
            s.retake_sources.hint(target),
        );
        Some(Self {
            target,
            clip,
            marks: Ends::new(0, 2),
            info: None,
            keyframes: Vec::new(),
            probe: Some(probe),
            error: None,
        })
    }
    fn valid(&self, s: &Studio) -> bool {
        s.board.get(self.target.node).is_some_and(|n| {
            n.kind == Kind::Video && n.roll.clip(self.target.take) == Some(&self.clip)
        })
    }
    fn poll(&mut self, tx: &mut Tx) -> bool {
        let Some(p) = &self.probe else {
            return false;
        };
        let (result, kfs) = match p.answers.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => {
                tx.wake_after(Duration::from_millis(65));
                return false;
            }
            Err(TryRecvError::Disconnected) => (Err("未能完成候选核验".into()), Vec::new()),
        };
        self.probe = None;
        match result {
            Ok(source) => {
                self.marks = Ends::new(0, source.frames);
                self.keyframes = kfs;
                self.info = Some(source);
            }
            Err(e) => self.error = Some(e),
        }
        true
    }
    fn hits_keyframe_boundary(&self, start: u32, end: u32) -> Option<bool> {
        let info = self.info.as_ref()?;
        if self.keyframes.len() != info.frames as usize {
            return (start == 0 && end >= info.frames).then_some(true);
        }
        let start_ok = start == 0 || self.keyframes.get(start as usize).copied() == Some(true);
        let end_ok = end >= info.frames || self.keyframes.get(end as usize).copied() == Some(true);
        Some(start_ok && end_ok)
    }
    fn range(&self) -> Result<(u32, u32), String> {
        self.marks.span(self.verified()?.frames)
    }
    fn verified(&self) -> Result<&RetakeSource, String> {
        self.info.as_ref().ok_or_else(|| {
            self.error
                .clone()
                .unwrap_or_else(|| "正在核对画面、帧率和音轨…".into())
        })
    }
    fn version(&self, s: &Studio) -> usize {
        s.board
            .get(self.target.node)
            .and_then(|n| n.roll.iter().position(|t| t.id == self.target.take))
            .map_or(0, |i| i + 1)
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
enum Guide {
    Pair,
    First,
    Reference,
}
#[derive(Copy, Clone, PartialEq)]
enum Page {
    Prepare,
    Assemble,
}
pub(super) struct Editor {
    base: Take,
    patch: Option<Take>,
    link: Option<RetakeLink>,
    reviewed: Option<Target>,
    initial_range: Option<(u32, u32)>,
    root: PathBuf,
    canvas: u64,
    page: Page,
    preview_patch: bool,
    guide: Guide,
    anchored_reference: bool,
    inherit_continuity: bool,
    no_onscreen_text: bool,
    dialogue_line_id: Option<u64>,
    lip_sync: bool,
    audio_mode: RetakeAudioMode,
    use_previous: bool,
    use_next: bool,
    fit: RetakeFit,
    cursor: u32,
    seek: bool,
    prompt: TextEdit,
    task: Option<u64>,
    error: Option<String>,
    discard: bool,
    dirty: bool,
    exiting: Option<bool>,
}

impl Editor {
    fn ready(&self, s: &Studio) -> bool {
        self.task.is_none()
            && !self.discard
            && self.root == s.session.root
            && self.canvas == s.board.active_canvas_id()
    }
    fn valid(&self, s: &Studio) -> bool {
        self.root == s.session.root
            && self.canvas == s.board.active_canvas_id()
            && self.base.valid(s)
            && s.compare.is_some()
    }
    fn selected(&self) -> &Take {
        if self.preview_patch
            && let Some(patch) = &self.patch
        {
            patch
        } else {
            &self.base
        }
    }
    fn current(&self, s: &Studio) -> u32 {
        let selected = self.selected();
        if !self.seek
            && let Some(q) = &selected.info
            && let Some(player) = s.player_for(selected.target)
            && !player.is_seeking()
            && let Some(t) = s.scrub.or_else(|| player.presented_time())
        {
            return crate::video::cfr_frame(t, q.fps).min(q.frames - 1);
        }
        self.cursor
    }
    fn anchors(&self) -> Result<(u32, Option<u32>), String> {
        let (a, b) = self.base.range()?;
        let n = self.base.verified()?.frames;
        let first = if self.use_previous {
            a.saturating_sub(1)
        } else {
            a
        };
        let last = if self.use_next { b.min(n - 1) } else { b - 1 };
        Ok((first, (self.guide != Guide::First).then_some(last)))
    }
    fn master_pack_name(&self, s: &Studio) -> Option<String> {
        let node = s.board.get(self.base.target.node)?;
        let pack_id = node
            .shot
            .as_deref()
            .and_then(|sh| sh.continuity_pack_id)
            .or_else(|| {
                node.roll
                    .clip(self.base.target.take)
                    .and_then(|c| c.generation.as_ref())
                    .and_then(|o| o.continuity.as_deref())
                    .and_then(|ct| ct.pack_id)
            })?;
        s.board
            .continuity_packs
            .get(&pack_id)
            .map(|p| p.name.clone())
    }
    fn prepare(&self) -> Result<PrepareRetake, String> {
        let info = self.base.verified()?;
        let (start, end) = self.base.range()?;
        let (first_frame, last_frame) = self.anchors()?;
        Ok(self.build_prepare(
            start,
            end,
            info.fps,
            first_frame,
            last_frame,
            Some(info.clone()),
        ))
    }
    fn dialogue_line_frames(&self, s: &Studio, line_id: u64) -> Option<(u32, u32)> {
        let info = self.base.info.as_ref()?;
        let line = s
            .board
            .get(self.base.target.node)?
            .dialogue
            .as_deref()?
            .line(line_id)?;
        let fps = u64::from(info.fps);
        let frames = info.frames;
        if frames < 2 {
            return None;
        }
        let start = ((u64::from(line.start_ms) * fps) / 1000).min(u64::from(frames - 2)) as u32;
        let end = ((u64::from(line.end_ms) * fps).div_ceil(1000))
            .clamp(u64::from(start + 2), u64::from(frames)) as u32;
        Some((start, end))
    }
    fn apply_dialogue_line(&mut self, s: &Studio, line_id: u64) -> Option<u32> {
        let (start, end) = self.dialogue_line_frames(s, line_id)?;
        self.base.marks = Ends::new(start, end);
        self.dialogue_line_id = Some(line_id);
        self.dirty = true;
        self.error = None;
        Some(start)
    }
    fn build_prepare(
        &self,
        start: u32,
        end: u32,
        fps: u32,
        first_frame: u32,
        last_frame: Option<u32>,
        source: Option<RetakeSource>,
    ) -> PrepareRetake {
        let t = self.base.target;
        let ref_mode = self.guide == Guide::Reference;
        PrepareRetake {
            node_id: t.node,
            take_id: t.take,
            start,
            end,
            fps,
            first_frame,
            last_frame,
            reference: ref_mode && !self.anchored_reference,
            anchored_reference: ref_mode && self.anchored_reference,
            inherit_continuity: self.inherit_continuity,
            continuity_pack_id: None,
            anchor_strength: None,
            no_onscreen_text: Some(self.no_onscreen_text),
            dialogue_line_id: self.dialogue_line_id,
            lip_sync: self.lip_sync,
            lip_sync_audio_node_id: None,
            performance_mode: self
                .lip_sync
                .then_some(paida_generation::PerformanceMode::LipSync),
            prompt: self.prompt.text.trim().to_owned(),
            source,
        }
    }
    fn recipe(&self, s: &Studio) -> Result<Retake, String> {
        let base = self.base.verified()?;
        let patch = self
            .patch
            .as_ref()
            .ok_or("请先拍摄一版或在画布添加补拍素材")?;
        if !patch.valid(s) {
            return Err("补拍素材已改变，请重新选择".into());
        }
        let b = patch.verified()?;
        let (start, end) = self.base.range()?;
        let (patch_start, patch_end) = patch.range()?;
        let t = self.base.target;
        let p = patch.target;
        let op = Retake {
            node_id: t.node,
            take_id: t.take,
            patch_node_id: p.node,
            patch_take_id: p.take,
            start,
            end,
            patch_start,
            patch_end,
            fps: base.fps,
            fit: self.fit,
            audio_mode: self.audio_mode,
            source: Some(base.clone()),
            patch: Some(b.clone()),
        };
        op.validate()?;
        Ok(op)
    }
    fn available(&self, s: &Studio) -> Vec<Target> {
        let mut choices = Vec::new();
        for node in s.board.nodes.values().filter(|n| n.kind == Kind::Video) {
            let related = node.retake_plan.as_ref().is_some_and(|p| {
                p.node_id == self.base.target.node && p.take_id == self.base.target.take
            });
            for c in node.roll.iter() {
                let t = Target {
                    node: node.id,
                    take: c.id,
                };
                if t != self.base.target {
                    choices.push((
                        !related,
                        std::cmp::Reverse(t.node),
                        std::cmp::Reverse(t.take),
                        t,
                    ));
                }
            }
        }
        choices.sort_by_key(|q| (q.0, q.1, q.2));
        choices.into_iter().map(|q| q.3).collect()
    }
}

impl Studio {
    pub(in crate::studio) fn open_retake_for_dialogue_line(
        &mut self,
        node: u64,
        take: u64,
        line_id: u64,
        tx: &mut Tx,
    ) {
        self.open_retake(node, take, tx);
        if let Some(ed) = self.retake.as_mut() {
            ed.page = Page::Prepare;
            ed.preview_patch = false;
            ed.guide = Guide::Reference;
            ed.anchored_reference = true;
            ed.dialogue_line_id = Some(line_id);
            ed.lip_sync = true;
        }
    }
    pub(super) fn open_retake(&mut self, node: u64, take: u64, tx: &mut Tx) {
        if self.recut.is_some() || self.retake.is_some() || self.project_transition_pending() {
            return;
        }
        let from = Target { node, take };
        let reviewed = super::compare::reviewed_retake(self, from);
        let link = self
            .board
            .get(node)
            .and_then(|n| n.retake_plan.as_deref())
            .cloned();
        let target = link
            .as_ref()
            .map(|l| Target {
                node: l.node_id,
                take: l.take_id,
            })
            .unwrap_or(from);
        let Some(base) = Take::new(self, target) else {
            self.jobs
                .note("原片已移除，请从需要替换的视频上打开局部重拍");
            return;
        };
        let patch = if link.is_some() {
            Take::new(self, from)
        } else {
            None
        };
        if link.is_some() && patch.is_none() {
            self.jobs.note("请先生成补拍素材");
            return;
        }
        if self.storage.project.is_none() {
            self.jobs.note("请先打开可写项目");
            return;
        }
        self.sync_text();
        if self.compare.is_none() {
            let idx = self
                .board
                .get(node)
                .and_then(|n| {
                    n.roll
                        .iter()
                        .filter(|c| Some(c.id) != n.roll.main().map(|v| v.id))
                        .position(|c| c.id == take)
                })
                .unwrap_or_default();
            self.start_comparison(node, idx);
        }
        self.stop_retake_media();
        let page = if link.is_some() {
            Page::Assemble
        } else {
            Page::Prepare
        };
        let dialogue_line_id = link.as_ref().and_then(|l| l.dialogue_line_id);
        self.retake = Some(Editor {
            base,
            patch,
            link,
            reviewed,
            initial_range: None,
            root: self.session.root.clone(),
            canvas: self.board.active_canvas_id(),
            page,
            preview_patch: page == Page::Assemble,
            guide: Guide::Pair,
            anchored_reference: true,
            inherit_continuity: true,
            no_onscreen_text: true,
            dialogue_line_id,
            lip_sync: false,
            audio_mode: RetakeAudioMode::KeepOriginal,
            use_previous: false,
            use_next: false,
            fit: RetakeFit::Stretch,
            cursor: 0,
            seek: false,
            prompt: TextEdit::new(""),
            task: None,
            error: None,
            discard: false,
            dirty: false,
            exiting: None,
        });
        tx.instant();
        tx.wake_after(Duration::from_millis(45));
    }
    fn stop_retake_media(&mut self) {
        self.stop_audio_playback();
        self.over = None;
        self.scrub = None;
        self.pointer_on_controls = false;
        self.compare_context = None;
        self.deck.stop();
        self.reconcile();
    }
    pub(super) fn poll_retake(&mut self, tx: &mut Tx) -> bool {
        let Some(ed) = &self.retake else {
            return false;
        };
        if !ed.valid(self) {
            self.retake = None;
            self.stop_retake_media();
            self.jobs.note("已离开原片，补拍面板已关闭");
            return true;
        }
        if let Some(id) = ed.task {
            if let Some(r) = self.jobs.receipt(id)
                && matches!(r.status, "running" | "stopping")
            {
                tx.wake_after(Duration::from_millis(70));
                return false;
            }
            self.finish_retake(id);
            tx.instant();
            return true;
        }
        let ed = self.retake.as_mut().unwrap();
        let base_ready = ed.base.poll(tx);
        let patch_ready = ed.patch.as_mut().is_some_and(|p| p.poll(tx));
        if patch_ready && let Some(patch) = &ed.patch {
            self.retake_sources.remember(patch);
        }
        if base_ready && ed.base.info.is_some() {
            self.retake_sources.remember(&ed.base);
            let preselected_line = ed.dialogue_line_id.filter(|_| ed.page == Page::Prepare);
            let ed = self.retake.as_ref().unwrap();
            let range = recall::recall(self, ed, ed.base.info.as_ref().unwrap());
            let pre_frames = preselected_line.and_then(|lid| ed.dialogue_line_frames(self, lid));
            let ed = self.retake.as_mut().unwrap();
            match range {
                Ok(range) => {
                    range.apply(ed);
                    if let Some((start, end)) = pre_frames {
                        ed.base.marks = Ends::new(start, end);
                        ed.guide = Guide::Reference;
                        ed.anchored_reference = true;
                    }
                }
                Err(message) => {
                    ed.base.error = Some(message);
                    ed.base.info = None;
                }
            }
        }
        let ed = self.retake.as_ref().unwrap();
        let selected_ready = if ed.preview_patch {
            patch_ready
        } else {
            base_ready
        };
        if selected_ready && ed.selected().info.is_some() {
            let first = ed.selected().range().map_or(0, |p| p.0);
            self.retake_seek(first, false);
            return true;
        }
        let ed = self.retake.as_ref().unwrap();
        if ed.seek && self.player_for(ed.selected().target).is_some() {
            self.retake_seek(ed.cursor, false);
            return true;
        }
        base_ready || patch_ready
    }
    fn finish_retake(&mut self, task: u64) {
        let Some(ed) = self.retake.as_mut() else {
            return;
        };
        ed.task = None;
        let original = ed.base.target;
        let mode = ed.page;
        let Some(report) = self.session.jobs.receipt(task) else {
            ed.error = Some("未找到补拍记录，请返回画布核对候选".into());
            return;
        };
        if report.status != "completed" {
            ed.error = Some(report.message.clone());
            return;
        }
        let (node, take) = (report.node_id, report.take_id);
        let Some(id) = node else {
            ed.error = Some("未能定位补拍结果".into());
            return;
        };
        self.retake = None;
        self.stop_retake_media();
        if mode == Page::Prepare {
            self.compare = None;
            self.compare_reference = None;
            self.compare_grid = false;
            self.focus_task_node(id);
        } else if let Some(take) = take
            && id == original.node
        {
            self.start_comparison(id, 0);
            if !super::compare::set_pair(self, original, Target { node: id, take }) {
                self.open_task_target(Some(id), Some(take));
            }
        } else {
            self.jobs.note("请回到原片检查最新的补拍候选");
        }
    }
}
