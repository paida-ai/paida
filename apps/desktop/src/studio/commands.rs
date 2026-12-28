//! Apply a project receipt to the current window. Transport authorization is
//! fixed before a request enters the inbox. Never upgrade an incoming grant.
use super::Studio;
use paida_service::{
    Access, Operation, Output, Permission,
    dispatch::Request,
    host::{self, Reply},
};

impl Studio {
    pub(super) fn commit_command(&mut self, request: Request) -> Output {
        self.submit(request).map(|(output, _)| output)
    }

    fn submit(&mut self, request: Request) -> Result<(serde_json::Value, Option<u64>), String> {
        // Queries must never force a write. Save a pending edit before a
        // mutation so host::commit also sees its revision for if_revision.
        if !request.is_director_generation_plan() {
            if !matches!(
                request.permission(),
                Permission::Read | Permission::Media | Permission::Display
            ) {
                self.stage_flush_pending()?;
            }
            self.sync_text();
        }
        self.update_viewport();
        let previous = self.board.active_canvas_id();
        let (value, changes) = match host::commit(&mut self.session, request)? {
            Reply::Applied { value, changes } => (value, changes),
            Reply::Playback(action) => {
                return self.external_player(action).map(|output| (output, None));
            }
            Reply::AudioPlayback(action) => {
                return self
                    .external_audio_player(action)
                    .map(|output| (output, None));
            }
            Reply::StageViewport(action) => {
                return self
                    .external_stage_viewport(action)
                    .map(|output| (output, None));
            }
        };
        if self.board.active_canvas_id() != previous {
            self.after_canvas_switch(previous);
        }
        if changes.reset_playback {
            self.deck.stop();
            self.reconcile();
            if self.recut.take().is_some() || self.retake.take().is_some() {
                self.stop_audio_playback();
            }
            self.compare = None;
            self.compare_reference = None;
            self.compare_grid = false;
        }
        if changes.rebind_selection {
            self.after_edit();
            if self
                .compare
                .is_some_and(|(n, _)| self.board.get(n).is_none())
            {
                self.compare = None;
            }
        }
        if changes.revised {
            self.release_outside_view();
            self.stage_reload_if_open();
        }
        Ok((value, changes.queued))
    }

    /// Only the confirmation dialog supplies an approved revision. Local
    /// operations such as an offline tint have no grant to contact a provider.
    pub(super) fn enqueue(
        &mut self,
        operation: Operation,
        approved: Option<u64>,
    ) -> Result<u64, String> {
        // Only the reviewed, one-shot native video operation can release
        // motion or sound. This does not grant access to the remote inbox.
        let reviewed_tracks = approved.is_some()
            && matches!(
                &operation,
                Operation::Generate(a) | Operation::ImageGenerate(a)
                    if a.confirm
                        && ((a.if_input_fingerprint.is_some()
                            && (!a.video_reference_ids.is_empty()
                                || !a.audio_reference_ids.is_empty()))
                            || a.first_frame_id.is_some()
                            || a.last_frame_id.is_some()
                            || a.continuity_pack_id.is_some()
                            || matches!(
                                a.performance_mode,
                                Some(
                                    paida_generation::PerformanceMode::LipSync
                                        | paida_generation::PerformanceMode::VoiceGuide
                                )
                            ))
            );
        let access = Access {
            write: true,
            read_media: reviewed_tracks,
            allow_generation: approved.is_some(),
            ..Access::default()
        };
        let request = Request::checked(access, operation, approved)?;
        let (_, task) = self.submit(request)?;
        task.ok_or_else(|| "未获得任务编号，请检查任务状态".into())
    }

    /// Gestures commit a typed edit once. Pointer motion and text composition
    /// stay local, and this route cannot authorize a paid provider call.
    pub(super) fn edit(&mut self, operation: Operation) -> bool {
        let owner = Access {
            write: true,
            ..Access::default()
        };
        let result = Request::checked(owner, operation, None)
            .and_then(|request| self.commit_command(request));
        if let Err(error) = result {
            self.session.jobs.note(error);
            return false;
        }
        true
    }
}
