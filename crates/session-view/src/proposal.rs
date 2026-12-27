//! Proposal cards keep generation, parameter editing and local changes distinct.
use crate::{
    ProposalCardVm, ProposalStatus, TimelineAction, TimelineHost,
    model::{split_unicode_chunks, truncate_chars},
};
use paida_ui::{
    Window,
    controls::{self, Style},
    paint::*,
    tokens::*,
};
use rune::{El, el};

fn status_colors(status: ProposalStatus) -> (Swatch, Swatch) {
    match status {
        ProposalStatus::Pending => (ACCENT_SOFT, BLUE),
        ProposalStatus::Approved => (WARNING_BG, WARNING),
        ProposalStatus::Executed => (SUCCESS_BG, SUCCESS),
        ProposalStatus::Rejected => (PAPER, LESS),
        ProposalStatus::Failed | ProposalStatus::Stale => (DANGER_BG, DANGER),
    }
}

pub(crate) fn render_proposal<H: Window + TimelineHost + 'static>(
    thread_id: u64,
    message_id: u64,
    card: &ProposalCardVm,
    w: f32,
) -> El {
    let inner_w = (w - space::MD * 2.).max(120.);
    let (status, (badge_bg, badge_ink)) = match (&card.generation, card.status) {
        (Some(_), ProposalStatus::Pending) => ("待生成", (ACCENT_SOFT, BLUE)),
        (Some(_), ProposalStatus::Rejected) => ("已放弃", (PAPER, LESS)),
        (Some(g), ProposalStatus::Executed) if g.task.is_some() => ("已提交", (ACCENT_SOFT, BLUE)),
        (Some(_), ProposalStatus::Executed) => ("待核对", (WARNING_BG, WARNING)),
        (_, status) => (status.label(), status_colors(status)),
    };
    let call_id = card.call_id.clone();
    let toggle_id = call_id.clone();

    let header = el()
        .size(inner_w, 26.)
        .shrink_by(0.)
        .child(
            caption(
                truncate_chars(&card.title, 20),
                font::CAPTION,
                font::BOLD,
                INK,
            )
            .max_w((inner_w - 98.).max(40.))
            .single_line()
            .truncate_fade()
            .absolute(0., 5.),
        )
        .child(
            el().size(56., 20.)
                .radius(radius::CHIP)
                .fill(c(badge_bg))
                .center()
                .child(caption(status, font::DETAIL, font::MEDIUM, badge_ink))
                .absolute((inner_w - 90.).max(0.), 3.),
        )
        .child(
            controls::tool(
                format!("proposal-toggle-{call_id}"),
                if card.expanded { "up" } else { "drop" },
                if card.expanded {
                    "收起提案详情"
                } else {
                    "展开提案详情"
                },
                26.,
                26.,
                Style::Plain,
                move |host: &mut H, tx| {
                    let out = crate::dispatch_action(
                        host,
                        TimelineAction::ToggleProposalDetails {
                            thread_id,
                            message_id,
                            call_id: toggle_id.clone(),
                        },
                    );
                    if out.redraw {
                        tx.instant();
                    }
                },
            )
            .absolute((inner_w - 26.).max(0.), 0.),
        );

    let mut body = rune::col()
        .w(inner_w)
        .gap(space::XS)
        .shrink_by(0.)
        .child(el().size(inner_w, space::XS).shrink_by(0.))
        .child(header);

    if let Some(issue) = &card.issue {
        let stale_names = if !card.stale_labels.is_empty() {
            card.stale_labels.join("、")
        } else {
            card.stale_refs
                .iter()
                .map(|id| format!("节点 {id}"))
                .collect::<Vec<_>>()
                .join("、")
        };
        let text = if stale_names.is_empty() {
            issue.clone()
        } else {
            format!("{issue}（关联内容：{stale_names}）")
        };
        body = body.child(render_banner(inner_w, text, DANGER_BG, DANGER));
    } else if let Some(note) = &card.notice {
        body = body.child(render_banner(inner_w, note.clone(), WARNING_BG, WARNING));
    }

    if let Some(generation) = &card.generation {
        body = body.child(render_generation(
            generation,
            &call_id,
            inner_w,
            card.expanded,
        ));
    }

    if card.is_pending_decision {
        let approve_id = card.call_id.clone();
        let reject_id = card.call_id.clone();
        let approve_enabled = card.can_decide && card.valid;
        let reject_enabled = card.can_decide;
        let generation = card.generation.is_some();
        let btn_w = if generation {
            (inner_w - 2. * space::XS) / 3.
        } else {
            ((inner_w - space::XS) * 0.5).clamp(64., 132.)
        };
        let mut actions = el().size(inner_w, metrics::HIT).shrink_by(0.);
        actions = actions.child(
            controls::button(
                format!("proposal-reject-{}", card.call_id),
                if generation { "放弃" } else { "拒绝" },
                btn_w,
                metrics::HIT,
                false,
                reject_enabled,
                move |host: &mut H, tx| {
                    let out = crate::dispatch_action(
                        host,
                        TimelineAction::DecideProposal {
                            thread_id,
                            message_id,
                            call_id: reject_id.clone(),
                            approve: false,
                        },
                    );
                    if out.redraw {
                        tx.instant();
                    }
                },
            )
            .absolute(0., 0.),
        );
        if generation {
            let settings_id = call_id.clone();
            actions = actions.child(
                controls::button(
                    format!("proposal-parameters-{call_id}"),
                    "参数",
                    btn_w,
                    metrics::HIT,
                    false,
                    approve_enabled,
                    move |host: &mut H, tx| {
                        let out = crate::dispatch_action(
                            host,
                            TimelineAction::GenerationSettings {
                                thread_id,
                                message_id,
                                call_id: settings_id.clone(),
                            },
                        );
                        if out.redraw {
                            tx.instant();
                        }
                    },
                )
                .absolute(btn_w + space::XS, 0.),
            );
        }
        let (key, title, left) = if generation {
            (
                format!("proposal-generate-{call_id}"),
                "生成",
                2. * (btn_w + space::XS),
            )
        } else {
            (
                format!("proposal-approve-{call_id}"),
                "应用提案",
                btn_w + space::XS,
            )
        };
        actions = actions.child(
            controls::button(
                key,
                title,
                btn_w,
                metrics::HIT,
                true,
                approve_enabled,
                move |host: &mut H, tx| {
                    if generation && tx.key_repeat() {
                        return;
                    }
                    let action = if generation {
                        TimelineAction::Generate {
                            thread_id,
                            message_id,
                            call_id: approve_id.clone(),
                        }
                    } else {
                        TimelineAction::DecideProposal {
                            thread_id,
                            message_id,
                            call_id: approve_id.clone(),
                            approve: true,
                        }
                    };
                    if crate::dispatch_action(host, action).redraw {
                        tx.instant();
                    }
                },
            )
            .absolute(left, 0.),
        );
        body = body.child(actions);
    }

    for target in &card.targets {
        body = body.child(render_target(
            target,
            inner_w,
            card.expanded,
            card.show_diff,
            card.status,
        ));
    }
    for draft in &card.drafts {
        body = body.child(render_draft(draft, inner_w, card.expanded));
    }

    if let Some(locate) = &card.locate {
        let btn_key = format!("proposal-locate-{}", card.call_id);
        let locate_id = card.call_id.clone();
        let can_track = card.generation.as_ref().is_some_and(|g| g.can_track);
        let btn_w = if can_track {
            ((inner_w - space::XS) / 2.).min(108.)
        } else {
            inner_w.min(108.)
        };
        let accessible_name = if locate.enabled {
            locate.label.clone()
        } else {
            format!("{}（{}）", locate.label, locate.tooltip)
        };
        let btn = controls::button(
            btn_key.clone(),
            &locate.label,
            btn_w,
            metrics::HIT,
            false,
            locate.enabled,
            move |host: &mut H, tx| {
                let out = crate::dispatch_action(
                    host,
                    TimelineAction::LocateProposalNodes {
                        thread_id,
                        message_id,
                        call_id: locate_id.clone(),
                    },
                );
                if out.redraw {
                    tx.instant();
                }
            },
        )
        .label(accessible_name);
        let mut actions = el().size(inner_w, metrics::HIT).shrink_by(0.).child(
            paida_ui::hint::<H>(btn, &btn_key, &locate.tooltip)
                .absolute((inner_w - btn_w).max(0.), 0.),
        );
        if can_track {
            let call_id = card.call_id.clone();
            actions = actions.child(
                controls::button(
                    format!("proposal-task-{call_id}"),
                    "查看任务",
                    btn_w,
                    metrics::HIT,
                    false,
                    true,
                    move |host: &mut H, tx| {
                        let out = crate::dispatch_action(
                            host,
                            TimelineAction::TrackGeneration {
                                thread_id,
                                message_id,
                                call_id: call_id.clone(),
                            },
                        );
                        if out.redraw {
                            tx.instant();
                        }
                    },
                )
                .absolute(0., 0.),
            );
        }
        body = body.child(actions);
    }

    body = body.child(el().size(inner_w, space::XS).shrink_by(0.));
    rune::row()
        .key(format!("proposal-{}", card.call_id))
        .role("group")
        .label(format!("画布提案 {}", card.title))
        .w(w)
        .radius(radius::CONTROL)
        .fill(c(SURF))
        .border(
            space::HAIR,
            c(if card.status == ProposalStatus::Pending && card.valid {
                FIELD.active
            } else {
                EDGE_SOFT
            }),
        )
        .shrink_by(0.)
        .child(el().size(space::MD, 1.).shrink_by(0.))
        .child(body)
        .child(el().size(space::MD, 1.).shrink_by(0.))
}

fn render_banner(w: f32, text: String, bg: Swatch, tone: Swatch) -> El {
    let content = label(text, font::CAPTION, tone)
        .max_w((w - space::SM).max(80.))
        .wrap()
        .shrink_by(0.);
    rune::row()
        .w(w)
        .radius(radius::SMALL)
        .fill(c(bg))
        .shrink_by(0.)
        .child(el().size(space::XS, 1.).shrink_by(0.))
        .child(
            rune::col()
                .w((w - space::SM).max(80.))
                .shrink_by(0.)
                .child(el().size(1., space::XXS).shrink_by(0.))
                .child(content)
                .child(el().size(1., space::XXS).shrink_by(0.)),
        )
        .child(el().size(space::XS, 1.).shrink_by(0.))
}

fn render_generation(g: &crate::GenerationCardVm, call_id: &str, w: f32, expanded: bool) -> El {
    let mut body = rune::col().w(w).gap(space::XS).shrink_by(0.).child(
        caption(&g.destination, font::CAPTION, font::MEDIUM, INK)
            .max_w(w)
            .wrap(),
    );
    if let Some(task) = &g.task {
        let mut status = label(task, font::CAPTION, SECONDARY)
            .max_w(w)
            .wrap()
            .shrink_by(0.);
        if g.completed {
            status = status.key(format!("proposal-completed-{call_id}"));
        }
        body = body.child(status);
        if !expanded {
            return body;
        }
        body = body.child(
            caption(
                "原始提案 · 参数变更见提交记录",
                font::CAPTION,
                font::MEDIUM,
                LESS,
            )
            .max_w(w)
            .wrap()
            .shrink_by(0.),
        );
    }
    if !g.sources.is_empty() {
        if expanded {
            for source in &g.sources {
                body = body.child(label(source, font::DETAIL, SECONDARY).max_w(w).wrap());
            }
        } else {
            body = body.child(
                label(g.sources.join("  ·  "), font::DETAIL, SECONDARY)
                    .max_w(w)
                    .max_lines(2)
                    .wrap(),
            );
        }
    }
    if !g.prompt.is_empty() {
        if expanded {
            body = body.child(label("提案提示词", font::DETAIL, MUTED));
            body = append_text_chunks(body, &g.prompt, w, INK);
        } else {
            body = body.child(
                label(truncate_chars(&g.prompt, 96), font::CAPTION, LESS)
                    .max_w(w)
                    .max_lines(2)
                    .wrap(),
            );
        }
    }
    body
}

fn render_target(
    target: &crate::ProposalTargetVm,
    w: f32,
    expanded: bool,
    show_diff: bool,
    status: ProposalStatus,
) -> El {
    let inner = (w - space::SM).max(80.);
    let mut box_el = rune::col()
        .w(inner)
        .gap(space::XXS)
        .shrink_by(0.)
        .child(el().size(inner, space::XXS).shrink_by(0.));
    let heading =
        if show_diff && target.old_title != target.new_title && !target.old_title.is_empty() {
            format!("修订「{}」→「{}」", target.old_title, target.new_title)
        } else if !target.new_title.is_empty() {
            format!("修订「{}」", target.new_title)
        } else {
            format!("修订节点 {}", target.node_id)
        };
    box_el = box_el.child(
        caption(heading, font::CAPTION, font::MEDIUM, INK)
            .max_w(inner)
            .wrap()
            .shrink_by(0.),
    );
    if expanded {
        if show_diff {
            box_el = box_el.child(label("原内容", font::DETAIL, MUTED).shrink_by(0.));
            box_el = append_text_chunks(box_el, &target.old_prompt, inner, LESS);
            box_el = box_el.child(label("新内容", font::DETAIL, BLUE).shrink_by(0.));
            box_el = append_text_chunks(box_el, &target.new_prompt, inner, INK);
        } else {
            let section_label = if status == ProposalStatus::Executed {
                "修订内容"
            } else {
                "建议内容"
            };
            box_el = box_el.child(label(section_label, font::DETAIL, MUTED).shrink_by(0.));
            box_el = append_text_chunks(box_el, &target.new_prompt, inner, SECONDARY);
        }
    } else {
        box_el = box_el.child(
            label(truncate_chars(&target.new_prompt, 96), font::CAPTION, LESS)
                .max_w(inner)
                .max_lines(2)
                .wrap()
                .shrink_by(0.),
        );
    }
    box_el = box_el.child(el().size(inner, space::XXS).shrink_by(0.));
    rune::row()
        .w(w)
        .radius(radius::SMALL)
        .fill(c(CARD))
        .shrink_by(0.)
        .child(el().size(space::XXS, 1.).shrink_by(0.))
        .child(box_el)
        .child(el().size(space::XXS, 1.).shrink_by(0.))
}

fn render_draft(draft: &crate::ProposalDraftVm, w: f32, expanded: bool) -> El {
    let inner = (w - space::SM).max(80.);
    let mut meta = format!("新建{} · {}", draft.kind_label, draft.title);
    if let Some(role) = &draft.role_label {
        meta.push_str(&format!("（{role}）"));
    }
    let mut box_el = rune::col()
        .w(inner)
        .gap(space::XXS)
        .shrink_by(0.)
        .child(el().size(inner, space::XXS).shrink_by(0.))
        .child(
            caption(meta, font::CAPTION, font::MEDIUM, INK)
                .max_w(inner)
                .wrap()
                .shrink_by(0.),
        );
    if !draft.input_labels.is_empty() {
        let refs = draft.input_labels.join("、");
        box_el =
            box_el.child(label(format!("关联输入：{refs}"), font::DETAIL, MUTED).shrink_by(0.));
    } else if !draft.inputs.is_empty() {
        let refs = draft
            .inputs
            .iter()
            .map(|id| format!("节点 {id}"))
            .collect::<Vec<_>>()
            .join("、");
        box_el =
            box_el.child(label(format!("关联输入：{refs}"), font::DETAIL, MUTED).shrink_by(0.));
    }
    if expanded {
        box_el = append_text_chunks(box_el, &draft.prompt, inner, SECONDARY);
    } else {
        box_el = box_el.child(
            label(truncate_chars(&draft.prompt, 96), font::CAPTION, LESS)
                .max_w(inner)
                .max_lines(2)
                .wrap()
                .shrink_by(0.),
        );
    }
    box_el = box_el.child(el().size(inner, space::XXS).shrink_by(0.));
    rune::row()
        .w(w)
        .radius(radius::SMALL)
        .fill(c(CARD))
        .shrink_by(0.)
        .child(el().size(space::XXS, 1.).shrink_by(0.))
        .child(box_el)
        .child(el().size(space::XXS, 1.).shrink_by(0.))
}

fn append_text_chunks(mut parent: El, text: &str, max_w: f32, tone: Swatch) -> El {
    for chunk in split_unicode_chunks(text, 600) {
        parent = parent.child(
            label(chunk.to_owned(), font::CAPTION, tone)
                .max_w(max_w)
                .wrap()
                .shrink_by(0.),
        );
    }
    parent
}
