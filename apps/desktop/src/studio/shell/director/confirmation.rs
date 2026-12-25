//! Confirm the actual model, reference scope and allowed proposals before sending.
use super::chat::{DIRECTOR_COMPOSER, draft_snapshot, ref_scope};
use super::context::thread_send_summary;
use super::*;
use crate::canvas::Kind;
use paida_ui::appearance::Elevation;

fn estimate_text_height(text: &str, max_w: f32, font_size: f32) -> f32 {
    let usable = (max_w - 2.).max(40.);
    let line_h = (font_size * 1.48).ceil();
    let mut lines = 0usize;
    for part in text.split('\n') {
        let width = part.chars().fold(0_f32, |acc, ch| {
            acc + if ch.is_ascii() {
                font_size * 0.62
            } else {
                font_size * 1.08
            }
        });
        lines += ((width / usable).ceil() as usize).max(1);
    }
    lines.max(1) as f32 * line_h + 2.
}

fn opt_in_checkbox(inner_w: f32, checked: bool) -> El {
    const LABEL: &str = "本次对话内，相同范围的纯文字不再提醒";
    const TIP: &str = "仅限当前对话的纯文字发送；切换模型、重载配置、切换项目或对话、添加引用、开启图片或修改建议、或重启后均会重新提醒";
    let control = controls::action(
        "director-confirm-suppress",
        LABEL,
        inner_w,
        24.,
        |s: &mut Studio, tx| {
            let draft = draft_snapshot(s);
            s.director_dispatch_composer(ComposerEvent::ToggleSuppressPlainText(draft), tx);
        },
    )
    .role("checkbox")
    .checked(checked)
    .shrink_by(0.)
    .radius(radius::SMALL)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .child(
        rect(
            2.,
            4.,
            16.,
            16.,
            radius::CHIP,
            if checked { BLUE } else { SURF },
        )
        .border(space::HAIR, c(if checked { BLUE } else { EDGE_STRONG }))
        .center()
        .child(icon("check", 11., if checked { ON_PRIMARY } else { SURF })),
    )
    .child(
        label(LABEL, font::DETAIL, SECONDARY)
            .max_w((inner_w - 26.).max(80.))
            .single_line()
            .truncate_fade()
            .absolute(24., 5.),
    );
    paida_ui::hint::<Studio>(control, "director-confirm-suppress", TIP)
}

pub(super) fn confirm_card(s: &Studio, w: f32, h: f32) -> Option<El> {
    let state = s.shell.work.slots.get(&DIRECTOR_COMPOSER)?;
    if !state.confirm_open() {
        return None;
    }
    let model = state.active_model()?;
    let include_images = state.include_images();
    let tools_enabled = state.tools_enabled();
    let scope = ref_scope(s);
    let draft = draft_snapshot(s);
    let availability = super::chat::send_availability(s);
    let history = thread_send_summary(s, model);
    let can_suppress = state.can_suppress_plain_text(&draft);
    let suppress_checked = can_suppress && state.suppress_draft();

    let card_w = (w - space::MD * 2.).clamp(260., 352.);
    let inner_w = card_w - space::SM * 2.;
    let summary_inner_w = inner_w - space::SM * 2.;
    let avail_h = (h - 52.).max(160.);

    let target_line = format!(
        "目标：{} · {}",
        trim(model.display_service(), 16),
        trim(model.display_model(), 20)
    );
    let switch_line = history.switched_model.then(|| {
        if history.prior_messages > 0 {
            format!(
                "切换模型：本对话原属 {} · {}，本次将把历史内容一并发送给 {} · {}。",
                trim(&history.prev_service_label, 14),
                trim(&history.prev_model_label, 16),
                trim(model.display_service(), 14),
                trim(model.display_model(), 16),
            )
        } else {
            format!(
                "切换模型：已从 {} · {} 切换为 {} · {}。",
                trim(&history.prev_service_label, 14),
                trim(&history.prev_model_label, 16),
                trim(model.display_service(), 14),
                trim(model.display_model(), 16),
            )
        }
    });
    let current_line = if scope.total == 0 {
        "本次：当前输入（未引用画布节点）".to_owned()
    } else {
        format!("本次：当前输入 + {}", scope.describe(include_images))
    };
    let refs_line = if s.shell.work.refs.is_empty() {
        None
    } else {
        let names: Vec<String> = s
            .shell
            .work
            .refs
            .iter()
            .take(4)
            .map(|id| match s.board.get(*id) {
                None => "已删除节点".to_owned(),
                Some(n) => {
                    let title = trim(&n.title, 10);
                    if n.kind == Kind::Audio {
                        format!("{title}（音频文字）")
                    } else {
                        title
                    }
                }
            })
            .collect();
        let suffix = if s.shell.work.refs.len() > names.len() {
            format!(" 等 {} 项", s.shell.work.refs.len())
        } else {
            String::new()
        };
        Some(format!("涉及：{}{suffix}", names.join("、")))
    };
    let history_line = if history.prior_messages == 0 {
        "历史：新对话，无历史消息".to_owned()
    } else {
        let mut parts = vec!["用户与助手文字"];
        if history.has_prior_ref_summaries {
            parts.push("引用摘要");
        }
        if tools_enabled && history.has_prior_tool_results && history.has_prior_proposals {
            parts.push("提案与工具结果");
        } else if tools_enabled && history.has_prior_tool_results {
            parts.push("工具结果");
        } else if history.has_prior_proposals {
            parts.push("提案摘要");
        }
        format!(
            "历史：本对话已有 {} 条消息（{}）将一并发送",
            history.prior_messages,
            parts.join("、")
        )
    };
    let tools_line = if tools_enabled {
        "修改建议：已开启（发送工具定义，提案需确认后才应用）"
    } else {
        "修改建议：未开启（仅回复文字）"
    };
    let privacy_line = "不包含未引用画布节点、本机路径、配置凭据或音频文件。";
    let charge_line = "可能按外部服务计费；默认每次发送均需确认。";
    let no_suppress_line = "含引用、图片、修改建议或跨模型切换时，每次均需确认。";

    let mut summary_items = vec![(
        label(target_line.clone(), font::CAPTION, INK)
            .max_w(summary_inner_w)
            .single_line()
            .truncate_fade(),
        (font::CAPTION * 1.48).ceil() + 2.,
    )];
    if let Some(level) = state.reasoning_level() {
        summary_items.push((
            label(
                format!("思考强度  {}", super::model_menu::level_label(Some(level))),
                font::CAPTION,
                INK,
            )
            .key("director-confirm-reasoning")
            .max_w(summary_inner_w)
            .single_line()
            .truncate_fade(),
            (font::CAPTION * 1.48).ceil() + 2.,
        ));
    }
    if let Some(ref sw) = switch_line {
        summary_items.push((
            label(sw.clone(), font::DETAIL, WARNING)
                .max_w(summary_inner_w)
                .wrap(),
            estimate_text_height(sw, summary_inner_w, font::DETAIL),
        ));
    }
    summary_items.push((
        label(current_line.clone(), font::CAPTION, SECONDARY)
            .max_w(summary_inner_w)
            .wrap(),
        estimate_text_height(&current_line, summary_inner_w, font::CAPTION),
    ));
    if let Some(ref rl) = refs_line {
        summary_items.push((
            label(rl.clone(), font::DETAIL, LESS)
                .max_w(summary_inner_w)
                .max_lines(2)
                .wrap(),
            estimate_text_height(rl, summary_inner_w, font::DETAIL)
                .min((font::DETAIL * 1.48).ceil() * 2. + 2.),
        ));
    }
    summary_items.push((
        label(history_line.clone(), font::DETAIL, SECONDARY)
            .max_w(summary_inner_w)
            .wrap(),
        estimate_text_height(&history_line, summary_inner_w, font::DETAIL),
    ));
    summary_items.push((
        label(tools_line, font::DETAIL, LESS)
            .max_w(summary_inner_w)
            .wrap(),
        estimate_text_height(tools_line, summary_inner_w, font::DETAIL),
    ));
    summary_items.push((
        label(privacy_line, font::DETAIL, MUTED)
            .max_w(summary_inner_w)
            .wrap(),
        estimate_text_height(privacy_line, summary_inner_w, font::DETAIL),
    ));

    let est_items_h = summary_items.iter().map(|(_, ih)| *ih).sum::<f32>()
        + space::XXS * summary_items.len().saturating_sub(1) as f32;
    let charge_h = estimate_text_height(charge_line, inner_w, font::DETAIL);
    let suppress_el = if can_suppress {
        opt_in_checkbox(inner_w, suppress_checked)
    } else {
        label(no_suppress_line, font::DETAIL, MUTED)
            .max_w(inner_w)
            .wrap()
            .shrink_by(0.)
    };
    let suppress_h = if can_suppress {
        24.
    } else {
        estimate_text_height(no_suppress_line, inner_w, font::DETAIL)
    };
    let fixed_h =
        space::SM * 2. + 22. + charge_h + suppress_h + metrics::HIT + space::XXS * 4. + 8.;
    let max_summary_h = (avail_h - fixed_h).max(72.);
    let max_inner_h = (max_summary_h - space::SM * 2.).max(48.);
    let summary = if est_items_h > max_inner_h {
        let mut scroller = rune::col()
            .key("director-confirm-summary")
            .size(summary_inner_w, max_inner_h)
            .gap(space::XXS)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(radius::SMALL);
        for (item, _) in summary_items {
            scroller = scroller.child(item.shrink_by(0.));
        }
        el().size(inner_w, max_summary_h)
            .padding(space::SM)
            .radius(radius::SMALL)
            .fill(c(CARD))
            .shrink_by(0.)
            .child(scroller)
    } else {
        let mut col = rune::col()
            .w(inner_w)
            .padding(space::SM)
            .gap(space::XXS)
            .radius(radius::SMALL)
            .fill(c(CARD))
            .shrink_by(0.);
        for (item, _) in summary_items {
            col = col.child(item);
        }
        col
    };

    let can_confirm = availability.enabled && scope.deleted_count == 0;
    let btn_w = ((inner_w - space::XS) * 0.5).clamp(80., 148.);
    let buttons = el()
        .size(inner_w, metrics::HIT)
        .shrink_by(0.)
        .child(
            controls::button(
                "director-cancel-send",
                "取消",
                btn_w,
                metrics::HIT,
                false,
                true,
                |s: &mut Studio, tx| {
                    s.director_dispatch_composer(ComposerEvent::CancelConfirm, tx);
                },
            )
            .absolute(0., 0.),
        )
        .child(
            controls::button(
                "director-confirm-send",
                "确认发送",
                btn_w,
                metrics::HIT,
                true,
                can_confirm,
                |s: &mut Studio, tx| s.confirm_director_send(tx),
            )
            .absolute(btn_w + space::XS, 0.),
        );

    let content = rune::col()
        .key("director-confirm-card")
        .role("dialog")
        .label("确认发送到外部服务")
        .w(card_w)
        .padding(space::SM)
        .gap(space::XXS)
        .radius(radius::MENU)
        .fill(c(MENU))
        .border(space::HAIR, c(EDGE_STRONG))
        .elevation(POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .on_secondary_press_local(|_: &mut Studio, _, _| {})
        .child(
            el().size(inner_w, 22.)
                .shrink_by(0.)
                .child(icon("warning", 16., WARNING).absolute(0., 3.))
                .child(title("确认发送到外部服务", font::CONTROL, 22., 1.)),
        )
        .child(summary)
        .child(
            label(charge_line, font::DETAIL, MUTED)
                .max_w(inner_w)
                .wrap()
                .shrink_by(0.),
        )
        .child(suppress_el)
        .child(buttons);

    Some(
        box_at(0., 0., w, h)
            .on_wheel_any(|_, _| true)
            .on_magnify(|_: &mut Studio, _, _| true)
            .on_secondary_press_local(|_: &mut Studio, _, _| {})
            .child(
                super::super::panel_backing(w, h)
                    .fill(c(SCRIM).alpha(0.28))
                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                        s.director_dispatch_composer(ComposerEvent::CancelConfirm, tx);
                    }),
            )
            .child(box_at(0., 44., w, avail_h).center().child(content)),
    )
}
