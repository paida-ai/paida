//! In-panel overlays for the Director float: model picker, inline `@` mention
//! popover, and explicit external-send confirmation card.
use super::chat::{
    DIRECTOR_COMPOSER, DIRECTOR_MENTIONS, active_mode, mention_candidates, ref_scope,
};
use super::*;
use crate::studio::services::SettingsSection;
use paida_feature_composer_input::{ComposerEvent, ComposerMode};
use paida_feature_mentions::{MentionKind, MentionsEvent};
use paida_ui::appearance::Elevation;

pub(super) fn model_picker(s: &Studio, w: f32, h: f32) -> Option<El> {
    let state = s.shell.work.slots.get(&DIRECTOR_COMPOSER)?;
    if !state.picker_open() {
        return None;
    }
    let models = state.models();
    let width = (w - space::MD * 2.).clamp(220., 348.);
    let row_h = 44.;
    let body_h = (models.len() as f32 * row_h).min(h - 160.).max(row_h);
    let height = body_h + 78.;
    let active = state.active_model();

    let mut list = rune::col()
        .size(width - space::SM, body_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);

    for (i, model) in models.iter().enumerate() {
        let selected = active.is_some_and(|a| a.matches(&model.service_id, &model.model_id));
        let sid = model.service_id.clone();
        let mid = model.model_id.clone();
        let mut caps = Vec::new();
        if model.supports_vision {
            caps.push("视觉");
        }
        if model.supports_tools {
            caps.push("提案");
        }
        let subtitle = if caps.is_empty() {
            format!("{} · 纯文本", model.display_service())
        } else {
            format!("{} · {}", model.display_service(), caps.join(" / "))
        };
        let row = controls::action(
            format!("director-model-opt-{i}"),
            format!("{} {}", model.display_service(), model.display_model()),
            width - space::SM,
            row_h,
            move |s: &mut Studio, tx| {
                s.director_dispatch_composer(
                    ComposerEvent::SelectModel {
                        service_id: sid.clone(),
                        model_id: mid.clone(),
                    },
                    tx,
                );
            },
        )
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .a11y_selected(selected)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(
            caption(
                trim(model.display_model(), 24),
                font::BODY,
                font::MEDIUM,
                INK,
            )
            .max_w(width - 56.)
            .single_line()
            .truncate_fade()
            .absolute(space::SM, 6.),
        )
        .child(
            label(trim(&subtitle, 28), font::DETAIL, LESS)
                .max_w(width - 56.)
                .single_line()
                .truncate_fade()
                .absolute(space::SM, 25.),
        );
        let row = if selected {
            row.fill(c(TOOL.active))
                .child(icon("check", 14., BLUE).absolute(width - 36., 15.))
        } else {
            row
        };
        list = list.child(row);
    }

    let menu = rect(
        (w - width) - space::SM,
        86.,
        width,
        height,
        radius::MENU,
        MENU,
    )
    .key("director-models")
    .role("menu")
    .label("选择对话模型")
    .elevation(POPOVER_SHADOW)
    .child(super::super::panel_backing(width, height))
    .child(title("选择对话模型", font::CAPTION, space::MD, 11.))
    .child(
        controls::tool(
            "director-models-close",
            "close",
            "关闭模型列表",
            26.,
            26.,
            Style::Plain,
            |s: &mut Studio, tx| s.director_dispatch_composer(ComposerEvent::ClosePicker, tx),
        )
        .absolute(width - 34., 6.),
    )
    .child(list.absolute(space::XXS, 36.))
    .child(
        controls::button(
            "director-open-settings",
            "管理服务与模型…",
            width - space::MD,
            28.,
            false,
            true,
            |s: &mut Studio, _| s.open_settings(SettingsSection::Providers),
        )
        .absolute(space::XS, height - 36.),
    );

    Some(
        box_at(0., 0., w, h)
            .child(
                super::super::scrim(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.director_dispatch_composer(ComposerEvent::ClosePicker, tx);
                }),
            )
            .child(menu),
    )
}

pub(super) fn mentions_popover(s: &Studio, w: f32, composer_y: f32) -> Option<El> {
    let state = s.shell.work.slots.get(&DIRECTOR_MENTIONS)?;
    if !state.is_open() {
        return None;
    }
    let chat_mode = active_mode(s) == ComposerMode::Chat;
    let candidates = mention_candidates(s);
    let filtered = state.filter(&candidates, chat_mode);
    let width = (w - space::MD).clamp(220., 348.);
    let row_h = 34.;
    let max_rows = filtered.len().max(1).min(5);
    let height = 34. + max_rows as f32 * row_h + space::XS;
    let top = (composer_y - height - space::XXS).max(52.);

    let mut list = rune::col()
        .size(width - space::XS, max_rows as f32 * row_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);

    if filtered.is_empty() {
        list = list.child(center(
            "没有匹配的画布节点",
            font::CAPTION,
            MUTED,
            width - space::XS,
            row_h,
        ));
    } else {
        for (idx, item) in filtered.iter().enumerate() {
            let id = item.id;
            let selected = idx == state.active_index();
            let linked = s.shell.work.refs.contains(&id);
            let glyph = if linked {
                "check"
            } else {
                match item.kind {
                    MentionKind::Text => "text",
                    MentionKind::Image => "image",
                    MentionKind::Video => "video",
                    MentionKind::Audio => "sound",
                }
            };
            let row = controls::action(
                format!("mention-{id}"),
                format!("引用 {}", item.title),
                width - space::XS,
                row_h,
                move |s: &mut Studio, tx| {
                    s.director_dispatch_mention(MentionsEvent::Add(id), tx);
                },
            )
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .a11y_selected(selected)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(icon(glyph, 14., if linked { BLUE } else { LESS }).absolute(10., 10.))
            .child(
                txt(trim(&item.title, 18), font::CAPTION, INK, 30., 9.)
                    .max_w(width - 96.)
                    .single_line()
                    .truncate_fade(),
            )
            .child(
                caption(&item.role_label, font::DETAIL, font::NORMAL, MUTED)
                    .absolute(width - 52., 10.),
            );
            list = list.child(if selected {
                row.fill(c(TOOL.active))
            } else {
                row
            });
        }
    }

    let query_hint = if state.query().is_empty() {
        "引用画布节点".to_owned()
    } else {
        format!("筛选：{}", trim(state.query(), 16))
    };
    Some(
        rect(space::XS, top, width, height, radius::MENU, MENU)
            .key("director-mentions")
            .role("listbox")
            .label("引用画布节点")
            .elevation(POPOVER_SHADOW)
            .child(super::super::panel_backing(width, height))
            .child(title(query_hint, font::CAPTION, space::SM, 9.))
            .child(
                controls::tool(
                    "director-mentions-close",
                    "close",
                    "关闭节点引用",
                    24.,
                    24.,
                    Style::Plain,
                    |s: &mut Studio, tx| s.director_dispatch_mention(MentionsEvent::Close, tx),
                )
                .absolute(width - 30., 4.),
            )
            .child(list.absolute(space::XXS, 30.)),
    )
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
    let availability = super::chat::send_availability(s);

    let card_w = (w - space::MD * 2.).clamp(260., 352.);
    let card_h = 228_f32.min(h - 68.);
    let x = (w - card_w) * 0.5;
    let y = ((h - card_h) * 0.45).max(52.);
    let inner_w = card_w - space::MD * 2.;

    let mut content = rune::col()
        .size(card_w, card_h)
        .padding(space::MD)
        .gap(space::XXS)
        .radius(radius::MENU)
        .fill(c(MENU))
        .border(space::HAIR, c(FIELD.active))
        .elevation(POPOVER_SHADOW)
        .child(
            el().size(inner_w, 22.)
                .child(icon("warning", 16., WARNING).absolute(0., 3.))
                .child(title("确认发送至外部服务", font::CONTROL, 22., 1.)),
        )
        .child(
            label(
                format!(
                    "目标：{} · {}",
                    trim(model.display_service(), 16),
                    trim(model.display_model(), 20)
                ),
                font::CAPTION,
                INK,
            )
            .max_w(inner_w)
            .single_line()
            .truncate_fade(),
        )
        .child(
            label(
                format!("范围：{}", scope.describe(include_images)),
                font::CAPTION,
                SECONDARY,
            )
            .max_w(inner_w)
            .wrap(),
        )
        .child(
            label(
                if tools_enabled {
                    "提案工具：开启（仅生成待确认草稿，不自动修改画布）"
                } else {
                    "提案工具：关闭（仅返回文本回复）"
                },
                font::DETAIL,
                LESS,
            )
            .max_w(inner_w)
            .wrap(),
        )
        .child(
            label(
                "仅发送本次提示词与已批准引用；可能产生服务费用。",
                font::DETAIL,
                MUTED,
            )
            .max_w(inner_w)
            .wrap(),
        );

    let can_confirm = availability.enabled && scope.audio_count == 0 && scope.deleted_count == 0;
    let btn_w = ((inner_w - space::XS) * 0.5).clamp(80., 140.);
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
    content = content.child(buttons);

    Some(
        box_at(0., 0., w, h)
            .key("director-confirm-card")
            .role("dialog")
            .label("确认发送至外部服务")
            .child(
                super::super::panel_backing(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.director_dispatch_composer(ComposerEvent::CancelConfirm, tx);
                }),
            )
            .child(content.absolute(x, y)),
    )
}
