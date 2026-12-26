//! Confirm the actual model, reference scope and allowed proposals before sending.
use super::chat::{DIRECTOR_COMPOSER, draft_snapshot, ref_scope};
use super::context::thread_send_summary;
use super::*;
use crate::canvas::Kind;
use paida_feature_mentions::RefScope;
use paida_ui::appearance::Elevation;

fn scope_line(scope: RefScope, include_images: bool) -> String {
    if scope.total == 0 {
        "本次：当前输入（未引用画布节点）".to_string()
    } else if !include_images
        && scope.visual_asset_count > 0
        && scope.deleted_count == 0
        && scope.audio_count == 0
    {
        format!("本次：输入文字和 {} 项引用文字，不含图片像素", scope.total)
    } else {
        format!("本次：当前输入 + {}", scope.describe(include_images))
    }
}

fn reference_name(id: u64, title: &str) -> String {
    // 3D captures share the scene prefix. Keep the distinguishing camera or
    // shot suffix, and the same node number that the operator saw in the draft.
    let title = title.trim();
    let mut parts = title.rsplit('·').map(str::trim).filter(|s| !s.is_empty());
    let leaf = parts.next().unwrap_or_default();
    let name = if leaf == "深度图" {
        parts
            .next()
            .map_or_else(|| leaf.to_owned(), |cam| format!("{cam} · {leaf}"))
    } else if title.chars().count() > 10 {
        leaf.to_owned()
    } else {
        title.to_owned()
    };
    let count = name.chars().count();
    if count > 12 {
        let suffix = name.chars().skip(count - 11).collect::<String>();
        format!("#{id} …{suffix}")
    } else {
        format!("#{id} {name}")
    }
}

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
    let current_line = scope_line(scope, include_images);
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
                None => format!("#{id} 已删除节点"),
                Some(n) => {
                    let title = reference_name(*id, &n.title);
                    match n.kind {
                        Kind::Audio => format!("{title}（音频文字）"),
                        Kind::Video if include_images && n.roll.main().is_some() => {
                            format!("{title}（仅主候选封面）")
                        }
                        Kind::Stage3D if include_images => format!("{title}（仅片场封面）"),
                        _ => title,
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
        "修改建议：已开启（生成提案需另行查看费用并确认发送）"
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
                .wrap(),
            estimate_text_height(rl, summary_inner_w, font::DETAIL),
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

#[cfg(test)]
mod tests {
    use super::{RefScope, reference_name, scope_line};

    #[test]
    fn generation_confirmation_counts_only_attached_images_and_posters() {
        let scope = RefScope {
            total: 3,
            image_count: 1,
            video_count: 1,
            text_count: 1,
            visual_asset_count: 2,
            ..Default::default()
        };
        let images = scope_line(scope, true);
        assert!(images.contains("3 个引用（文字信息）"));
        assert!(images.contains("附带 2 张图片/封面"));
        assert!(!images.contains("不含图片像素"));
        let text = scope_line(scope, false);
        assert!(text.contains("3 项引用文字，不含图片像素"));
        assert!(!text.contains("附带"));
    }

    #[test]
    fn generation_confirmation_names_do_not_hide_the_camera_or_node_number() {
        assert_eq!(
            reference_name(4, "办公室 · 对话 · 预演 · 侧面近景"),
            "#4 侧面近景"
        );
        assert_eq!(reference_name(2, "办公室 · 对话 · 双人中景"), "#2 双人中景");
        assert_eq!(
            reference_name(3, "办公室 · 对话 · 双人中景 · 深度图"),
            "#3 双人中景 · 深度图"
        );
    }
}
