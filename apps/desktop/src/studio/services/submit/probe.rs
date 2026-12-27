//! Expensive local video/audio checks run on one worker per review. Keep
//! at most one pending replacement and discard stale results before display.
use super::*;
use std::{sync::mpsc, time::Duration};

type Work = Box<dyn FnOnce() -> CachedPlan + Send>;

#[derive(Default)]
pub(super) struct Probe {
    running: Option<mpsc::Receiver<CachedPlan>>,
    queued: Option<Work>,
    accept: bool,
}

impl Probe {
    pub fn invalidate(&mut self) {
        self.accept = false;
        self.queued = None;
    }

    pub fn submit(&mut self, work: Work) {
        if self.running.is_some() {
            self.accept = false;
            self.queued = Some(work);
            return;
        }
        let (send, rx) = mpsc::channel();
        self.running = Some(rx);
        self.accept = true;
        std::thread::spawn(move || {
            let _ = send.send(work());
        });
    }
}

impl Review {
    pub(in crate::studio::services) fn waiting(&self) -> bool {
        self.probe.accept || self.probe.queued.is_some()
    }

    pub(super) fn submit_probe(
        &mut self,
        session: &paida_core::Session,
        profile: &Profile,
        key: QuoteKey,
        options: render::Options,
    ) {
        let seed = options.seed;
        let digest = shot_ui::profile_digest(profile).ok();
        let work = session.generation_probe(self.id, self.kind, &self.prompt.text, options);
        self.probe.submit(Box::new(move || {
            let result = work();
            let mut cache = CachedPlan {
                key,
                seed,
                approved: None,
                workflow: None,
                provider_digest: digest,
                plan_size: None,
                quote: QuoteState::NotApplicable,
                plan_error: None,
            };
            match result {
                Ok(estimate) => {
                    cache.workflow = estimate.workflow.clone();
                    cache.plan_size = estimate.size;
                    cache.approved = Some(estimate);
                }
                Err(err) => cache.plan_error = Some(err),
            }
            cache
        }));
    }

    pub(in crate::studio::services) fn poll_probe(&mut self, tx: &mut rune::Tx) -> bool {
        let Some(rx) = &self.probe.running else {
            return false;
        };
        let finished = match rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => {
                tx.wake_after(Duration::from_millis(90));
                return false;
            }
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        self.probe.running = None;
        if let Some(work) = self.probe.queued.take() {
            self.probe.submit(work);
            tx.wake_after(Duration::from_millis(90));
            return false;
        }
        if !std::mem::take(&mut self.probe.accept) {
            return false;
        }
        self.plan_cache = finished;
        if self.plan_cache.is_none() {
            self.error = "本机素材检查未完成，请重新生成".into();
        }
        tx.instant();
        true
    }
}
