//! A local draft opened for one exact take on the comparison page. Only
//! explicit saves enter the shared write-only recut path. Adoption stays separate.
use super::*;
use history::{Draft, Sound, Timeline};
use paida_core::video::{Recut, RecutSource, probe_recut_source};
use paida_service::{Operation, operations::Task};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, TryRecvError, channel},
};
use timing::{Field, Timing};

mod edit;
mod exit;
mod history;
mod reuse;
mod sound;
#[cfg(test)]
mod tests;
mod timing;
mod view;
pub(super) use view::draw as view;

struct Probe {
    stop: Arc<AtomicBool>,
    result: Receiver<Result<RecutSource, String>>,
}

impl Probe {
    fn start(root: PathBuf, clip: Clip) -> Self {
        let (tx, result) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        std::thread::spawn(move || {
            let _ = tx.send(probe_recut_source(&root, &clip, &flag));
        });
        Self { stop, result }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[derive(Clone, Copy)]
enum Pending {
    Import(u64),
    Render(u64),
}

impl Pending {
    fn id(self) -> u64 {
        match self {
            Self::Import(id) | Self::Render(id) => id,
        }
    }
}

pub(super) struct Editor {
    target: Target,
    original: Clip,
    root: PathBuf,
    canvas: u64,
    instance: Arc<()>,
    probe: Option<Probe>,
    reuse: Option<reuse::Reuse>,
    timeline: Option<Timeline>,
    cursor: u32,
    pending_seek: bool,
    pending: Option<Pending>,
    sound_page: usize,
    splice: bool,
    discard: bool,
    exit: Option<exit::Exit>,
    error: Option<String>,
}

impl Editor {
    fn valid(&self, s: &Studio) -> bool {
        s.compare.is_some_and(|(node, _)| node == self.target.node)
            && self.root == s.session.root
            && self.canvas == s.board.active_canvas_id()
            && s.board.get(self.target.node).is_some_and(|n| {
                n.kind == Kind::Video
                    && n.roll.main().is_some()
                    && n.roll.clip(self.target.take) == Some(&self.original)
            })
    }

    fn editable(&self) -> bool {
        self.timeline.is_some() && self.pending.is_none() && !self.discard
    }

    fn ready(&self, s: &Studio) -> Result<(), String> {
        if !self.valid(s) || !self.editable() {
            return Err("原片或当前画布已改变，请重新打开重剪".into());
        }
        let line = self.timeline.as_ref().ok_or("请等待原片核验")?;
        if line.history.dragging() {
            return Err("请先完成拖动".into());
        }
        let voice = line.draft.sound.ok_or("请选择用来替换原音轨的环境声")?;
        let asset = sound::resolve(s, voice).ok_or("环境声已变更，请重新选择")?;
        if !sound::long_enough(asset, &line.draft.timing) {
            return Err(format!(
                "环境声太短，请至少选用 {:.3} 秒的音频",
                line.draft.timing.seconds(line.source.frames)
            ));
        }
        Ok(())
    }

    fn recipe(&self, s: &Studio) -> Result<Recut, String> {
        self.ready(s)?;
        let line = self.timeline.as_ref().ok_or("原片尚未核验")?;
        let sound = line.draft.sound.ok_or("请选择环境声")?;
        let recipe = Recut {
            node_id: self.target.node,
            take_id: self.target.take,
            ambience_node_id: sound.node,
            fps: line.source.fps,
            spans: line.draft.timing.spans(),
            source: Some(line.source.clone()),
        };
        recipe.validate()?;
        Ok(recipe)
    }
}

impl Studio {
    pub(super) fn open_recut(&mut self, target: Target) {
        if self.recut.is_some()
            || self.project_transition_pending()
            || !self.compare.is_some_and(|(id, _)| id == target.node)
        {
            return;
        }
        let Some(node) = self.board.get(target.node) else {
            return;
        };
        let Some(original) = node.roll.clip(target.take).cloned() else {
            return;
        };
        if node.kind != Kind::Video || node.roll.main().is_none() {
            return;
        }
        self.sync_text();
        self.stop_recut_media();
        let root = self.session.root.clone();
        let project = self.session.storage.project.is_some();
        self.recut = Some(Editor {
            target,
            probe: project.then(|| Probe::start(root.clone(), original.clone())),
            reuse: None,
            original,
            root,
            canvas: self.board.active_canvas_id(),
            instance: Arc::new(()),
            timeline: None,
            cursor: 0,
            pending_seek: false,
            pending: None,
            sound_page: 0,
            splice: false,
            discard: false,
            exit: None,
            error: (!project).then(|| "请先将素材导入可写项目".to_string()),
        });
    }

    fn stop_recut_media(&mut self) {
        self.stop_audio_playback();
        self.over = None;
        self.scrub = None;
        self.pointer_on_controls = false;
        self.deck.stop();
        self.reconcile();
    }

    // Audition, import, cancellation and draft confirmation are not navigation.
    // Keep the paused source surface mounted at its last inspection frame.
    pub(super) fn pause_recut_video(&mut self) {
        let Some(ed) = self.recut.as_ref() else {
            return;
        };
        let frame = ed.frame(self);
        let target = ed.target;
        if let Some(ed) = &mut self.recut {
            ed.cursor = frame;
        }
        self.scrub = None;
        if self.deck.active() == Some(target) {
            self.deck.pause(target);
            self.reconcile();
        }
    }

    fn close_recut(&mut self, discard: bool) {
        let Some(ed) = &mut self.recut else { return };
        if ed.pending.is_some() {
            return;
        }
        if !discard && ed.timeline.as_ref().is_some_and(Timeline::edited) {
            ed.discard = true;
            self.stop_audio_playback();
            self.pause_recut_video();
        } else {
            self.recut = None;
            self.stop_recut_media();
        }
    }

    fn save_recut(&mut self) {
        let Some(ed) = self.recut.as_ref().filter(|e| e.editable()) else {
            return;
        };
        let result = ed.recipe(self).and_then(|recipe| {
            self.stop_audio_playback();
            self.pause_recut_video();
            self.enqueue(Operation::Recut(recipe), None)
        });
        if let Some(ed) = &mut self.recut {
            match result {
                Ok(id) => {
                    ed.pending = Some(Pending::Render(id));
                    ed.error = None;
                }
                Err(err) => ed.error = Some(err),
            }
        }
    }

    fn cancel_recut(&mut self) {
        if let Some(pending) = self.recut.as_ref().and_then(|e| e.pending) {
            self.edit(Operation::Cancel(Task {
                task_id: pending.id(),
            }));
        }
    }

    pub(super) fn poll_recut(&mut self, tx: &mut Tx) -> bool {
        let Some(ed) = self.recut.as_ref() else {
            return false;
        };
        if !ed.valid(self) {
            self.recut = None;
            self.stop_recut_media();
            self.session.jobs.note("已离开原片，重剪草稿已关闭");
            return true;
        }
        if let Some(probe) = &ed.probe {
            let result = match probe.result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => {
                    tx.wake_after(Duration::from_millis(45));
                    return false;
                }
                Err(TryRecvError::Disconnected) => Err("未能完成原片核验".into()),
            };
            let ed = self.recut.as_mut().unwrap();
            ed.probe = None;
            match result {
                Ok(source) => self.recut_ready(source),
                Err(error) => ed.error = Some(error),
            }
            tx.instant();
            return true;
        }
        if let Some(pending) = ed.pending {
            let receipt = self.session.jobs.receipt(pending.id());
            if receipt.is_some_and(|r| matches!(r.status, "running" | "stopping")) {
                tx.wake_after(Duration::from_millis(90));
                return false;
            }
            self.finish_recut(pending, receipt.cloned());
            tx.instant();
            return true;
        }
        if ed.editable() && ed.pending_seek && self.player_for(ed.target).is_some() {
            self.recut_seek(ed.cursor, false);
            return true;
        }
        false
    }

    fn finish_recut(&mut self, pending: Pending, receipt: Option<paida_core::jobs::Receipt>) {
        let Some(ed) = self.recut.as_mut() else {
            return;
        };
        ed.pending = None;
        ed.exit = None;
        let Some(result) = receipt else {
            ed.error = Some("未找到任务回执，请返回对比页核对候选".into());
            return;
        };
        if result.status != "completed" {
            ed.error = Some(if result.status == "cancelled" {
                "已停止，草稿仍可继续调整".to_string()
            } else {
                result.message
            });
            return;
        }
        match (pending, result.node_id, result.take_id) {
            (Pending::Import(_), Some(node), Some(asset)) => {
                self.recut_pick_sound(Sound { node, asset });
            }
            (Pending::Render(_), Some(node), Some(take)) if node == ed.target.node => {
                let original = ed.target;
                self.recut = None;
                self.stop_recut_media();
                if !super::compare::set_pair(self, original, Target { node, take }) {
                    self.open_task_target(Some(node), Some(take));
                }
            }
            _ => ed.error = Some("回执和当前素材不匹配，请返回对比页核对".into()),
        }
    }
}
