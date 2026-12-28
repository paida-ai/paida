//! A send click owns a snapshot, even when a local audio/video probe needs a worker.
//! The optional editor has its own Review. Drawing or dismissing it never arms a send.
use super::{Id, Kind, Operation, Review, Studio, Task};
use paida_generation::Capability;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const CHECKING_MEDIA: &str = "正在检查参考素材";

struct Pending {
    root: PathBuf,
    review: Review,
}

#[derive(Default)]
pub(in crate::studio::services) struct DirectSubmissions {
    pending: Vec<Pending>,
    last_video: Option<(Id, Instant)>,
}

impl Studio {
    pub(in crate::studio) fn checking_media(&self, id: Id) -> bool {
        self.gen_ui.direct.pending.iter().any(|p| p.review.id == id)
    }

    pub(in crate::studio) fn open_generation_options(&mut self, id: Id) {
        if self.checking_media(id) {
            self.session.jobs.note(CHECKING_MEDIA);
            return;
        }
        if let Some(review) = self.prepare_canvas(id) {
            self.gen_ui.review = Some(review);
        }
    }

    /// The action is captured when the button is drawn. A stale stop action must never send.
    pub(in crate::studio) fn canvas_generation_action(&mut self, id: Id, stop: bool) {
        if stop {
            if let Some(task_id) = self.session.jobs.generating(id) {
                self.edit(Operation::Cancel(Task { task_id }));
            }
        } else {
            self.open_generation(id);
        }
    }

    pub(in crate::studio) fn open_generation(&mut self, id: Id) {
        if self.gen_ui.visible() || self.project_transition_pending() {
            return;
        }
        if self
            .session
            .board
            .get(id)
            .is_some_and(|n| n.kind == Kind::Audio)
        {
            self.generate_audio_now(id);
            return;
        }
        if self.checking_media(id) {
            self.session.jobs.note(CHECKING_MEDIA);
            return;
        }
        // Video permits explicit concurrent takes. A double click on a single send target
        // shouldn't generate a second task before the user sees that the first one started.
        if self
            .gen_ui
            .direct
            .last_video
            .is_some_and(|(node, at)| node == id && at.elapsed() < Duration::from_millis(350))
            && self.session.jobs.generating(id).is_some()
        {
            return;
        }
        let Some(review) = self.prepare_canvas(id) else {
            return;
        };
        if review.waiting() {
            self.gen_ui.direct.pending.push(Pending {
                root: self.session.root.clone(),
                review,
            });
            self.session.jobs.note(CHECKING_MEDIA);
        } else {
            self.send_once(review);
        }
    }

    fn send_once(&mut self, mut review: Review) {
        if !review.error.is_empty() {
            self.session.jobs.note(review.error);
            return;
        }
        match self.send_prepared(&mut review) {
            Ok(()) if review.kind == Kind::Video => {
                self.gen_ui.direct.last_video = Some((review.id, Instant::now()));
            }
            Ok(()) => {}
            Err(err) => self.session.jobs.note(err),
        }
    }

    pub(in crate::studio) fn generate_picture_now(
        &mut self,
        id: Id,
        op: Capability,
        prompt: String,
    ) {
        if self.gen_ui.visible() || self.project_transition_pending() {
            return;
        }
        self.review_picture(id, op, prompt);
        let Some(review) = self.gen_ui.review.take() else {
            return;
        };
        // An operation with several possible models and no default needs a real selection.
        if review.model.is_none() {
            self.gen_ui.review = Some(review);
        } else {
            self.send_once(review);
        }
    }

    pub(in crate::studio::services) fn poll_direct_submissions(
        &mut self,
        tx: &mut rune::Tx,
    ) -> bool {
        if self.gen_ui.direct.pending.is_empty() {
            return false;
        }
        let mut changed = false;
        for mut item in std::mem::take(&mut self.gen_ui.direct.pending) {
            if self.project_transition_pending()
                || item.root != self.session.root
                || item.review.revision != self.session.revision
            {
                self.session.jobs.note("项目或素材已变化，本次没有发送");
                changed = true;
            } else if item.review.poll_probe(tx) {
                // Remove before dispatch. No subsequent wake or dialog can resend the result.
                self.send_once(item.review);
                changed = true;
            } else {
                self.gen_ui.direct.pending.push(item);
            }
        }
        // A submitted task owns its own progress indicator. Retire only the
        // probe's notice, never an error or a newer message from another task.
        if self.gen_ui.direct.pending.is_empty() && self.session.jobs.message == CHECKING_MEDIA {
            self.session.jobs.note("");
        }
        changed
    }
}
