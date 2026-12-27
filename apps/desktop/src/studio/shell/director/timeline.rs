//! Read-only proposal preview caching, `TimelineHost` adapter, and `session_view`
//! view-model assembly for the Director floating panel.
use super::chat::{DIRECTOR_COMPOSER, DIRECTOR_EXTRAS, DIRECTOR_RT, has_chat_models};
use super::generation::generation_card;
use super::outcome::{
    live_outcome_ids, locate_proposal_nodes, node_display_label, project_scope_matches,
    resolve_proposal_outcome, revise_fallback_target,
};
use super::*;
use paida_core::{
    conversations::{Delivery, Message, Proposal, Reference, Role},
    director::{ProposalPreview, preview_on_canvas},
};
use paida_feature_composer_input::ComposerState;
use paida_feature_timeline_extras::{
    self as extras_feat, CardBadge, ExtrasEffect, ExtrasEvent, ExtrasState, ProposalKey,
    TimelineExtrasHost,
};
use paida_kernel::{HostEvent, HostFeedback};
use rune::TextEdit;
use session_view::{
    ProposalCardVm, ProposalDraftVm, ProposalLocateVm, ProposalStatus, ProposalTargetVm,
    SuggestionVm, TimelineAction, TimelineDelivery, TimelineHost, TimelineMessageVm,
    TimelineOutcome, TimelineRefVm, TimelineVm,
};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct PreviewCacheKey {
    pub thread_id: u64,
    pub message_id: u64,
    pub call_id: String,
    pub board_rev: u64,
    pub thread_ver: u64,
}

struct ExtrasAdapter<'a> {
    studio: &'a mut Studio,
}

impl HostFeedback for ExtrasAdapter<'_> {
    fn emit(&mut self, event: HostEvent) {
        if event == HostEvent::ClearHints {
            self.studio.shell.clear_hints();
        }
    }
}

impl TimelineExtrasHost for ExtrasAdapter<'_> {
    fn extras_mut(&mut self) -> &mut ExtrasState {
        let state = self
            .studio
            .shell
            .work
            .slots
            .get_or_default(&DIRECTOR_EXTRAS);
        if state.visible_limit() < 12 {
            *state = ExtrasState::new();
        }
        state
    }
}

pub(super) fn stage_meta(stage: Stage) -> (&'static str, [SuggestionVm; 3]) {
    match stage {
        Stage::Canvas => (
            "画布创作",
            [
                SuggestionVm {
                    icon: "person",
                    label: "换一套人物造型".into(),
                },
                SuggestionVm {
                    icon: "video",
                    label: "用参考图生成视频".into(),
                },
                SuggestionVm {
                    icon: "frame",
                    label: "优化这一组的构图".into(),
                },
            ],
        ),
        Stage::Assets | Stage::AssetList => (
            "资产设计",
            [
                SuggestionVm {
                    icon: "person",
                    label: "补充角色的造型细节".into(),
                },
                SuggestionVm {
                    icon: "video",
                    label: "设计场景的昼夜变化".into(),
                },
                SuggestionVm {
                    icon: "frame",
                    label: "整理这一场的道具".into(),
                },
            ],
        ),
        Stage::Script => (
            "剧本创作",
            [
                SuggestionVm {
                    icon: "person",
                    label: "补充这一场的动作".into(),
                },
                SuggestionVm {
                    icon: "video",
                    label: "整理对白和人物关系".into(),
                },
                SuggestionVm {
                    icon: "frame",
                    label: "标注出镜的角色".into(),
                },
            ],
        ),
        Stage::Shots => (
            "分镜设计",
            [
                SuggestionVm {
                    icon: "person",
                    label: "试两种近景".into(),
                },
                SuggestionVm {
                    icon: "video",
                    label: "保持对白，改变构图".into(),
                },
                SuggestionVm {
                    icon: "frame",
                    label: "标注这一镜的运镜".into(),
                },
            ],
        ),
        Stage::Edit => (
            "本集粗剪",
            [
                SuggestionVm {
                    icon: "person",
                    label: "检查剪辑节奏".into(),
                },
                SuggestionVm {
                    icon: "video",
                    label: "保留对白，调整画面".into(),
                },
                SuggestionVm {
                    icon: "frame",
                    label: "检查前后衔接".into(),
                },
            ],
        ),
    }
}

pub(super) fn refresh_preview_cache(s: &mut Studio) {
    let board_rev = s.session.revision;
    let Some(thread) = s.session.director_current().cloned() else {
        let rt = s.shell.work.slots.get_or_default(&DIRECTOR_RT);
        rt.previews.clear();
        rt.last_preview_rev = board_rev;
        return;
    };
    let mut needed = BTreeMap::new();
    for (idx, msg) in thread.messages.iter().enumerate() {
        if msg.role != Role::Assistant || msg.proposals.is_empty() {
            continue;
        }
        let user_refs = preceding_user_refs(&thread.messages, idx);
        for p in &msg.proposals {
            let key = PreviewCacheKey {
                thread_id: thread.id,
                message_id: msg.id,
                call_id: p.call_id.clone(),
                board_rev,
                thread_ver: thread.version,
            };
            let existing = s
                .shell
                .work
                .slots
                .get(&DIRECTOR_RT)
                .and_then(|rt| rt.previews.get(&key))
                .cloned();
            let preview = existing.unwrap_or_else(|| {
                preview_on_canvas(
                    &s.board,
                    &s.root,
                    user_refs,
                    p,
                    msg.canvas_id.unwrap_or_default(),
                )
            });
            needed.insert(key, preview);
        }
    }
    let rt = s.shell.work.slots.get_or_default(&DIRECTOR_RT);
    rt.previews = needed;
    rt.last_preview_rev = board_rev;
}

pub(super) fn preceding_user_refs(messages: &[Message], assistant_idx: usize) -> &[Reference] {
    messages[..assistant_idx]
        .iter()
        .rposition(|m| m.role == Role::User)
        .map_or(&[], |i| messages[i].refs.as_slice())
}

impl TimelineHost for Studio {
    fn completed_reply(&self, thread_id: u64, message_id: u64) -> Option<&str> {
        let thread = self.session.director_current()?;
        if self.shell.work.floating.fresh || thread.id != thread_id {
            return None;
        }
        let msg = thread.messages.iter().find(|m| m.id == message_id)?;
        (msg.role == Role::Assistant
            && msg.state == Delivery::Complete
            && !msg.text.trim().is_empty())
        .then_some(msg.text.as_str())
    }

    fn on_timeline(&mut self, action: TimelineAction) -> TimelineOutcome {
        match action {
            TimelineAction::Stop(thread_id) => {
                if let Err(err) = self.session.director_stop(thread_id) {
                    self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice = Some(err.clone());
                    self.session.jobs.note(err);
                }
                TimelineOutcome::REDRAW
            }
            TimelineAction::Continue => {
                if self.shell.work.message.text.trim().is_empty() {
                    let seed = "请继续上一条回复。";
                    let mut edit = TextEdit::new(seed).with_return_inserts_newline(true);
                    edit.set_caret(seed.len());
                    self.shell.work.message = edit;
                }
                TimelineOutcome::FOCUS_INPUT
            }
            TimelineAction::OpenSettings => {
                self.open_settings(super::super::super::services::SettingsSection::TextModels);
                TimelineOutcome::REDRAW
            }
            TimelineAction::PickSuggestion(idx) => {
                let (_, suggestions) = stage_meta(self.shell.work.stage);
                if let Some(item) = suggestions.get(idx) {
                    let mut value = self.shell.work.message.text.clone();
                    if !value.is_empty() {
                        value.push('\n');
                    }
                    value.push_str(&item.label);
                    let mut edit = TextEdit::new(&value).with_return_inserts_newline(true);
                    edit.set_caret(value.len());
                    self.shell.work.message = edit;
                }
                TimelineOutcome::FOCUS_INPUT
            }
            TimelineAction::SelectRef(id) => {
                if self.board.get(id).is_some() {
                    let [w, h] = self.editor.viewport.get();
                    self.enter_stage(self.shell.work.canvas());
                    self.locate_node(id, w, h);
                }
                TimelineOutcome::REDRAW
            }
            TimelineAction::LoadOlder => {
                let mut adapter = ExtrasAdapter { studio: self };
                let _ = extras_feat::step(&mut adapter, ExtrasEvent::LoadOlder { step_size: 24 });
                TimelineOutcome::REDRAW
            }
            TimelineAction::JumpLatest => {
                let mut adapter = ExtrasAdapter { studio: self };
                let _ = extras_feat::step(&mut adapter, ExtrasEvent::JumpLatest);
                TimelineOutcome::REDRAW
            }
            TimelineAction::ToggleProposalDetails {
                thread_id,
                message_id,
                call_id,
            } => {
                let key = ProposalKey::new(thread_id, message_id, call_id);
                let mut adapter = ExtrasAdapter { studio: self };
                let _ = extras_feat::step(&mut adapter, ExtrasEvent::ToggleDetails(key));
                TimelineOutcome::REDRAW
            }
            TimelineAction::LocateProposalNodes {
                thread_id,
                message_id,
                call_id,
            } => {
                locate_proposal_nodes(self, thread_id, message_id, &call_id);
                TimelineOutcome::REDRAW
            }
            TimelineAction::GenerationSettings {
                thread_id,
                message_id,
                call_id,
            } => {
                self.generation_action(ProposalKey::new(thread_id, message_id, call_id), false);
                TimelineOutcome::REDRAW
            }
            TimelineAction::Generate {
                thread_id,
                message_id,
                call_id,
            } => {
                self.generation_action(ProposalKey::new(thread_id, message_id, call_id), true);
                TimelineOutcome::REDRAW
            }
            TimelineAction::TrackGeneration {
                thread_id,
                message_id,
                call_id,
            } => {
                self.track_director_generation(thread_id, message_id, &call_id);
                TimelineOutcome::REDRAW
            }
            TimelineAction::DecideProposal {
                thread_id,
                message_id,
                call_id,
                approve,
            } => {
                self.decide_proposal(thread_id, message_id, call_id, approve);
                TimelineOutcome::REDRAW
            }
        }
    }
}

impl Studio {
    fn generation_action(&mut self, key: ProposalKey, submit: bool) {
        let (valid, pending) = self.proposal_flags(key.thread_id, key.message_id, &key.call_id);
        let busy = self.session.director_busy();
        let check = self
            .shell
            .work
            .slots
            .get_or_default(&DIRECTOR_EXTRAS)
            .can_decide(&key, busy, valid, pending, true);
        if let Err(reason) = check {
            self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice = Some(reason);
            return;
        }
        self.open_generation_if_proposed(&key, submit);
    }

    fn decide_proposal(&mut self, thread_id: u64, message_id: u64, call_id: String, approve: bool) {
        let busy = self.session.director_busy();
        let (valid, is_pending) = self.proposal_flags(thread_id, message_id, &call_id);
        let key = ProposalKey::new(thread_id, message_id, call_id);
        let effects = {
            let mut adapter = ExtrasAdapter { studio: self };
            extras_feat::step(
                &mut adapter,
                ExtrasEvent::Decide {
                    key: key.clone(),
                    approve,
                    busy,
                    valid,
                    is_pending,
                },
            )
        };
        for fx in effects {
            match fx {
                ExtrasEffect::ShowNotice(msg) => {
                    self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice = Some(msg.clone());
                    self.session.jobs.note(msg);
                }
                ExtrasEffect::CommitDecision { key, approve } => {
                    if approve && self.open_generation_if_proposed(&key, false) {
                        return;
                    }
                    let res = self.session.director_decide(
                        key.thread_id,
                        key.message_id,
                        &key.call_id,
                        approve,
                    );
                    match res {
                        Ok(affected) => {
                            if !affected.is_empty() {
                                self.after_edit();
                            }
                            let note = if approve {
                                "提案已应用到画布（支持撤销）"
                            } else {
                                "已拒绝提案，未修改画布"
                            };
                            let mut adapter = ExtrasAdapter { studio: self };
                            let _ = extras_feat::step(
                                &mut adapter,
                                ExtrasEvent::RecordDecisionResult {
                                    key,
                                    ok: true,
                                    message: None,
                                },
                            );
                            let rt = self.shell.work.slots.get_or_default(&DIRECTOR_RT);
                            rt.notice = None;
                            rt.history_dirty = true;
                            self.session.jobs.note(note);
                            refresh_preview_cache(self);
                        }
                        Err(err) => {
                            let mut adapter = ExtrasAdapter { studio: self };
                            let _ = extras_feat::step(
                                &mut adapter,
                                ExtrasEvent::RecordDecisionResult {
                                    key,
                                    ok: false,
                                    message: Some(err.clone()),
                                },
                            );
                            self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice =
                                Some(err.clone());
                            self.session.jobs.note(err);
                            refresh_preview_cache(self);
                        }
                    }
                }
            }
        }
    }

    fn proposal_flags(&self, thread_id: u64, message_id: u64, call_id: &str) -> (bool, bool) {
        let Some(thread) = self
            .session
            .director_current()
            .filter(|t| t.id == thread_id)
        else {
            return (false, false);
        };
        let Some(msg_idx) = thread.messages.iter().position(|m| m.id == message_id) else {
            return (false, false);
        };
        let msg = &thread.messages[msg_idx];
        let Some(prop) = msg.proposals.iter().find(|p| p.call_id == call_id) else {
            return (false, false);
        };
        let is_pending = prop.status == "pending" && msg.state == Delivery::Complete;
        let user_refs = preceding_user_refs(&thread.messages, msg_idx);
        let preview = self.cached_preview(thread.id, thread.version, msg, user_refs, prop);
        (preview.valid, is_pending)
    }

    pub(super) fn cached_preview(
        &self,
        thread_id: u64,
        thread_ver: u64,
        message: &Message,
        user_refs: &[Reference],
        prop: &Proposal,
    ) -> ProposalPreview {
        let key = PreviewCacheKey {
            thread_id,
            message_id: message.id,
            call_id: prop.call_id.clone(),
            board_rev: self.session.revision,
            thread_ver,
        };
        if let Some(hit) = self
            .shell
            .work
            .slots
            .get(&DIRECTOR_RT)
            .and_then(|rt| rt.previews.get(&key))
        {
            return hit.clone();
        }
        preview_on_canvas(
            &self.board,
            &self.root,
            user_refs,
            prop,
            message.canvas_id.unwrap_or_default(),
        )
    }
}

pub(super) fn timeline_view(s: &Studio, w: f32, h: f32) -> El {
    let vm = build_timeline_vm(s);
    session_view::view::<Studio>(&vm, w, h)
}

pub(super) fn build_timeline_vm(s: &Studio) -> TimelineVm {
    let (stage_name, suggestions) = stage_meta(s.shell.work.stage);
    let extras = s.shell.work.slots.get(&DIRECTOR_EXTRAS);
    let rt = s.shell.work.slots.get(&DIRECTOR_RT);
    let composer = s.shell.work.slots.get(&DIRECTOR_COMPOSER);
    let busy = s.session.director_busy();
    let project_matches = project_scope_matches(s);

    let Some(thread) = s.session.director_current() else {
        let mut vm = TimelineVm::empty(stage_name, suggestions.to_vec());
        vm.busy = busy;
        vm.show_stop_control = false;
        vm.error = rt
            .and_then(|r| r.notice.clone())
            .or_else(|| s.session.director_error().map(str::to_owned));
        vm.show_settings_cta = !has_chat_models(s);
        vm.model_badge = composer
            .and_then(ComposerState::active_model)
            .map(|m| m.display_model().to_owned());
        return vm;
    };

    let mut messages = Vec::with_capacity(thread.messages.len());
    for (idx, msg) in thread.messages.iter().enumerate() {
        let role = match msg.role {
            Role::User => session_view::TimelineRole::User,
            Role::Assistant => session_view::TimelineRole::Assistant,
            Role::Tool => session_view::TimelineRole::Tool,
        };
        let delivery = match msg.state {
            Delivery::Streaming => TimelineDelivery::Streaming,
            Delivery::Complete => TimelineDelivery::Complete,
            Delivery::Stopped => TimelineDelivery::Stopped,
            Delivery::Failed => TimelineDelivery::Failed,
            Delivery::Interrupted => TimelineDelivery::Interrupted,
        };
        let refs = msg
            .refs
            .iter()
            .map(|r| TimelineRefVm {
                node_id: r.node_id,
                title: r.title.clone(),
                kind_label: match r.kind.as_str() {
                    "image" => "图片",
                    "video" => "视频",
                    "audio" => "音频",
                    "stage3d" => "3D 导演台",
                    _ => "文本",
                }
                .into(),
                alive: s.board.get(r.node_id).is_some(),
            })
            .collect();
        let user_refs = preceding_user_refs(&thread.messages, idx);
        let proposals = msg
            .proposals
            .iter()
            .map(|p| {
                let preview = s.cached_preview(thread.id, thread.version, msg, user_refs, p);
                let key = ProposalKey::new(thread.id, msg.id, p.call_id.clone());
                let resolved = resolve_proposal_outcome(project_matches, thread.id, thread, idx, p);
                let generation = (p.name == "propose_generation").then(|| {
                    generation_card(
                        s,
                        p,
                        preview.generation.as_ref(),
                        user_refs,
                        resolved.as_ref().map(|(out, _)| out),
                    )
                });
                let live_ids = resolved
                    .as_ref()
                    .map(|(out, kinds)| live_outcome_ids(&s.board, out, kinds))
                    .unwrap_or_default();
                let pres = extras_feat::build_card_presentation(
                    &p.name,
                    &p.status,
                    preview.valid,
                    preview.issue,
                    resolved.as_ref().map(|(out, _)| out),
                    live_ids,
                );
                let status = match pres.badge {
                    CardBadge::Pending => ProposalStatus::Pending,
                    CardBadge::Approved => ProposalStatus::Approved,
                    CardBadge::Executed => ProposalStatus::Executed,
                    CardBadge::Rejected => ProposalStatus::Rejected,
                    CardBadge::Failed => ProposalStatus::Failed,
                    CardBadge::Stale => ProposalStatus::Stale,
                };
                let title = match p.name.as_str() {
                    "draft_nodes" => "新建草稿节点",
                    "revise_prompt" => "修订提示词",
                    "stage_apply" => "调整 3D 导演台",
                    "propose_generation" => {
                        match p.arguments.get("kind").and_then(|v| v.as_str()) {
                            Some("video") => "视频生成提案",
                            _ => "图片生成提案",
                        }
                    }
                    _ => "画布修改建议",
                };
                let stale_refs = if pres.show_stale_refs {
                    preview.stale_refs
                } else {
                    Vec::new()
                };
                let stale_labels = stale_refs
                    .iter()
                    .map(|&id| node_display_label(&s.board, user_refs, id))
                    .collect();
                let mut targets: Vec<ProposalTargetVm> = preview
                    .targets
                    .into_iter()
                    .map(|t| ProposalTargetVm {
                        node_id: t.node_id,
                        old_title: t.old_title,
                        new_title: t.new_title,
                        old_prompt: if pres.show_diff {
                            t.old_prompt
                        } else {
                            String::new()
                        },
                        new_prompt: t.new_prompt,
                    })
                    .collect();
                for st in preview.stage_edits {
                    let guard = if st.measured_protected {
                        " · 实测几何受保护"
                    } else {
                        ""
                    };
                    targets.push(ProposalTargetVm {
                        node_id: st.node_id,
                        old_title: st.title.clone(),
                        new_title: format!("{}（{} 项操作{guard}）", st.title, st.op_count),
                        old_prompt: String::new(),
                        new_prompt: st.summary,
                    });
                }
                if targets.is_empty()
                    && p.status != "pending"
                    && let Some(fallback) = revise_fallback_target(&s.board, user_refs, p)
                {
                    targets.push(fallback);
                }
                let drafts = preview
                    .drafts
                    .into_iter()
                    .map(|d| {
                        let input_labels = d
                            .inputs
                            .iter()
                            .map(|&id| node_display_label(&s.board, user_refs, id))
                            .collect();
                        ProposalDraftVm {
                            kind_label: match d.kind.as_str() {
                                "image" => "图片",
                                "video" => "视频",
                                "audio" => "音频",
                                _ => "文本",
                            }
                            .into(),
                            role_label: d
                                .role
                                .as_deref()
                                .and_then(extras_feat::role_display_label)
                                .map(str::to_owned),
                            title: d.title,
                            prompt: d.prompt,
                            inputs: d.inputs,
                            input_labels,
                        }
                    })
                    .collect();
                let locate = pres.locate.map(|loc| ProposalLocateVm {
                    label: loc.label.into(),
                    enabled: loc.enabled,
                    tooltip: loc.tooltip,
                });
                ProposalCardVm {
                    call_id: p.call_id.clone(),
                    title: title.into(),
                    status,
                    valid: preview.valid,
                    issue: pres.issue,
                    notice: pres.note,
                    stale_refs,
                    stale_labels,
                    generation,
                    targets,
                    drafts,
                    expanded: extras.is_some_and(|e| e.is_expanded(&key)),
                    can_decide: !busy
                        && msg.state == Delivery::Complete
                        && p.status == "pending"
                        && !extras.is_some_and(|e| e.is_handled(&key)),
                    is_pending_decision: p.status == "pending",
                    show_diff: pres.show_diff,
                    locate,
                }
            })
            .collect();
        messages.push(TimelineMessageVm {
            id: msg.id,
            role,
            text: msg.text.clone(),
            delivery,
            refs,
            proposals,
        });
    }

    let last_problem = thread
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant)
        .is_some_and(|m| {
            matches!(
                m.state,
                Delivery::Stopped | Delivery::Failed | Delivery::Interrupted
            )
        });
    let err = rt
        .and_then(|r| r.notice.clone())
        .or_else(|| s.session.director_error().map(str::to_owned));
    let show_settings_cta = err.as_deref().is_some_and(|e| {
        e.contains("配置") || e.contains("服务") || e.contains("模型") || e.contains("认证")
    });

    TimelineVm {
        thread_id: Some(thread.id),
        heading: thread.title.clone(),
        stage_name: stage_name.into(),
        empty_suggestions: suggestions.to_vec(),
        messages,
        visible_limit: extras.map_or(
            session_view::DEFAULT_WINDOW_LIMIT,
            ExtrasState::visible_limit,
        ),
        stick_bottom: extras.is_none_or(ExtrasState::stick_bottom),
        busy,
        show_stop_control: false,
        error: err,
        can_continue: !busy && last_problem,
        show_settings_cta,
        input_focus_key: "director-input".into(),
        model_badge: composer
            .and_then(ComposerState::active_model)
            .map(|m| m.display_model().to_owned()),
    }
}
