//! Read-only proposal preview card with explicit Apply / Reject decisions.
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
    let (badge_bg, badge_ink) = status_colors(card.status);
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
            .max_w((inner_w - 94.).max(40.))
            .single_line()
            .truncate_fade()
            .absolute(0., 5.),
        )
        .child(
            el().size(52., 20.)
                .radius(radius::CHIP)
                .fill(c(badge_bg))
                .center()
                .child(caption(
                    card.status.label(),
                    font::DETAIL,
                    font::MEDIUM,
                    badge_ink,
                ))
                .absolute((inner_w - 86.).max(0.), 3.),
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
        let mut notice = label(issue.clone(), font::CAPTION, DANGER)
            .max_w(inner_w - space::SM)
            .wrap()
            .shrink_by(0.);
        if !card.stale_refs.is_empty() {
            let ids = card
                .stale_refs
                .iter()
                .map(|id| format!("#{id}"))
                .collect::<Vec<_>>()
                .join("、");
            notice = label(format!("{issue}（关联节点：{ids}）"), font::CAPTION, DANGER)
                .max_w(inner_w - space::SM)
                .wrap()
                .shrink_by(0.);
        }
        body = body.child(
            rune::row()
                .w(inner_w)
                .radius(radius::SMALL)
                .fill(c(DANGER_BG))
                .shrink_by(0.)
                .child(el().size(space::XS, 1.).shrink_by(0.))
                .child(
                    rune::col()
                        .w((inner_w - space::SM).max(80.))
                        .shrink_by(0.)
                        .child(el().size(1., space::XXS).shrink_by(0.))
                        .child(notice)
                        .child(el().size(1., space::XXS).shrink_by(0.)),
                )
                .child(el().size(space::XS, 1.).shrink_by(0.)),
        );
    }

    if card.is_pending_decision {
        let approve_id = card.call_id.clone();
        let reject_id = card.call_id.clone();
        let approve_enabled = card.can_decide && card.valid;
        let reject_enabled = card.can_decide;
        let btn_w = ((inner_w - space::XS) * 0.5).clamp(64., 132.);
        let mut actions = el().size(inner_w, metrics::HIT).shrink_by(0.);
        actions = actions.child(
            controls::button(
                format!("proposal-reject-{}", card.call_id),
                "拒绝",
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
        actions = actions.child(
            controls::button(
                format!("proposal-approve-{}", card.call_id),
                "应用提案",
                btn_w,
                metrics::HIT,
                true,
                approve_enabled,
                move |host: &mut H, tx| {
                    let out = crate::dispatch_action(
                        host,
                        TimelineAction::DecideProposal {
                            thread_id,
                            message_id,
                            call_id: approve_id.clone(),
                            approve: true,
                        },
                    );
                    if out.redraw {
                        tx.instant();
                    }
                },
            )
            .absolute(btn_w + space::XS, 0.),
        );
        body = body.child(actions);
    }

    for target in &card.targets {
        body = body.child(render_target(target, inner_w, card.expanded));
    }
    for draft in &card.drafts {
        body = body.child(render_draft(draft, inner_w, card.expanded));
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

fn render_target(target: &crate::ProposalTargetVm, w: f32, expanded: bool) -> El {
    let inner = (w - space::SM).max(80.);
    let mut box_el = rune::col()
        .w(inner)
        .gap(space::XXS)
        .shrink_by(0.)
        .child(el().size(inner, space::XXS).shrink_by(0.));
    let heading = if target.old_title == target.new_title {
        format!("修订节点 #{} · {}", target.node_id, target.old_title)
    } else {
        format!(
            "修订节点 #{} · {} → {}",
            target.node_id, target.old_title, target.new_title
        )
    };
    box_el = box_el.child(
        caption(heading, font::CAPTION, font::MEDIUM, INK)
            .max_w(inner)
            .wrap()
            .shrink_by(0.),
    );
    if expanded {
        box_el = box_el.child(label("原内容", font::DETAIL, MUTED).shrink_by(0.));
        box_el = append_text_chunks(box_el, &target.old_prompt, inner, LESS);
        box_el = box_el.child(label("新内容", font::DETAIL, BLUE).shrink_by(0.));
        box_el = append_text_chunks(box_el, &target.new_prompt, inner, INK);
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
    if !draft.inputs.is_empty() {
        let refs = draft
            .inputs
            .iter()
            .map(|id| format!("#{id}"))
            .collect::<Vec<_>>()
            .join("、");
        box_el =
            box_el.child(label(format!("连线输入：{refs}"), font::DETAIL, MUTED).shrink_by(0.));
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
