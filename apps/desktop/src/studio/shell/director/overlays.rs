//! In-panel overlays for the Director float: model picker, inline `@` mention
//! popover, inline `/` skills popover, and explicit external-send confirmation card.
use super::chat::{
    DIRECTOR_COMPOSER, DIRECTOR_MENTIONS, DIRECTOR_RT, active_mode, draft_snapshot,
    mention_candidates, ref_scope,
};
use super::composer::provider_mark_for_service;
use super::context::thread_send_summary;
use super::*;
use crate::canvas::Kind;
use crate::studio::services::SettingsSection;
use hub::{SKILLS, Source};
use paida_feature_composer_input::{ComposerEvent, ComposerMode};
use paida_feature_mentions::{MentionKind, MentionsEvent};
use paida_ui::appearance::Elevation;

pub(super) fn model_picker(s: &Studio, w: f32, h: f32, composer_y: f32) -> Option<El> {
    let state = s.shell.work.slots.get(&DIRECTOR_COMPOSER)?;
    if !state.picker_open() || active_mode(s) != ComposerMode::Chat {
        return None;
    }
    let models = state.models();
    let width = (w - space::MD).clamp(240., 344.);
    let row_h = 42.;
    let avail_above = (composer_y - 56.).max(118.);
    let max_body_h = (avail_above - 76.).max(row_h);
    let body_h = (models.len() as f32 * row_h).min(max_body_h).max(row_h);
    let height = (body_h + 76.).min(avail_above);
    let menu_x = (w - width - space::XS).max(space::XS);
    let menu_y = (composer_y - height - 6.).max(50.);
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
            caps.push("识图");
        }
        if model.supports_tools {
            caps.push("修改建议");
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
            el().size(28., 28.)
                .radius(radius::SMALL)
                .fill(c(CARD))
                .border(space::HAIR, c(EDGE_SOFT))
                .center()
                .absolute(space::XS, 7.)
                .child(provider_mark_for_service(
                    s,
                    &model.service_id,
                    &model.model_id,
                    16.,
                )),
        )
        .child(
            caption(model.display_model(), font::BODY, font::MEDIUM, INK)
                .max_w(width - 84.)
                .single_line()
                .truncate_fade()
                .absolute(44., 5.),
        )
        .child(
            label(subtitle, font::DETAIL, LESS)
                .max_w(width - 84.)
                .single_line()
                .truncate_fade()
                .absolute(44., 23.),
        );
        let row = if selected {
            row.fill(c(TOOL.active))
                .child(icon("check", 14., BLUE).absolute(width - 34., 14.))
        } else {
            row
        };
        list = list.child(row);
    }

    let menu = rect(menu_x, menu_y, width, height, radius::MENU, MENU)
        .key("director-models")
        .role("menu")
        .label("选择对话模型")
        .border(space::HAIR, c(EDGE_SOFT))
        .elevation(POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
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
        .child(list.absolute(space::XXS, 35.))
        .child(
            controls::button(
                "director-open-settings",
                "管理服务与模型…",
                width - space::MD,
                28.,
                false,
                true,
                |s: &mut Studio, _| s.open_settings(SettingsSection::TextModels),
            )
            .absolute(space::XS, height - 35.),
        );

    Some(
        box_at(0., 0., w, h)
            .on_wheel_any(|_, _| true)
            .on_magnify(|_: &mut Studio, _, _| true)
            .child(
                super::super::scrim(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.director_dispatch_composer(ComposerEvent::ClosePicker, tx);
                }),
            )
            .child(menu),
    )
}

pub(super) fn prefs_popover(s: &Studio, w: f32, h: f32, composer_y: f32) -> Option<El> {
    if !s
        .shell
        .work
        .slots
        .get(&DIRECTOR_RT)
        .is_some_and(|rt| rt.prefs_open)
    {
        return None;
    }
    let state = s.shell.work.slots.get(&DIRECTOR_COMPOSER);
    let model = state.and_then(|c| c.active_model());
    let supports_vision = model.is_some_and(|m| m.supports_vision);
    let supports_tools = model.is_some_and(|m| m.supports_tools);
    let images_on = state.is_some_and(|c| c.include_images());
    let tools_on = state.is_some_and(|c| c.tools_enabled());
    let scope = ref_scope(s);
    let scope_text = scope.describe(images_on);
    let has_sel = !s.session.selected.is_empty();

    let width = (w - space::MD).clamp(248., 312.);
    let inner_w = width - space::MD;
    let height = 186.;
    let top = (composer_y - height - 6.).max(50.);

    let toggle_row = |key: &'static str,
                      name: &'static str,
                      desc: &'static str,
                      on: bool,
                      enabled: bool,
                      run: fn(&mut Studio, &mut Tx)| {
        let base = if enabled {
            controls::action(key, desc, inner_w, 40., run)
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
        } else {
            el().key(key)
                .label(desc)
                .role("button")
                .disabled(true)
                .size(inner_w, 40.)
        };
        let pill_bg = if !enabled {
            CARD
        } else if on {
            BLUE
        } else {
            SLOT
        };
        let knob_x = if on && enabled { 18. } else { 2. };
        base.radius(radius::ELEMENT)
            .a11y_selected(on && enabled)
            .child(
                caption(
                    name,
                    font::CAPTION,
                    font::MEDIUM,
                    if enabled { INK } else { DISABLED },
                )
                .absolute(space::XS, 5.),
            )
            .child(
                label(desc, font::DETAIL, if enabled { LESS } else { DISABLED })
                    .max_w(inner_w - 58.)
                    .single_line()
                    .truncate_fade()
                    .absolute(space::XS, 22.),
            )
            .child(
                el().size(34., 18.)
                    .radius(9.)
                    .fill(c(pill_bg))
                    .absolute(inner_w - 42., 11.)
                    .child(
                        el().size(14., 14.)
                            .radius(7.)
                            .fill(c(ON_PRIMARY))
                            .absolute(knob_x, 2.),
                    ),
            )
    };

    let sel_row = if has_sel {
        controls::action(
            "agent-options",
            "引用画布中选中的节点",
            inner_w,
            34.,
            |s: &mut Studio, tx| {
                for id in s.session.selected.clone() {
                    s.add_reference(id);
                }
                if let Some(rt) = s.shell.work.slots.get_mut(&DIRECTOR_RT) {
                    rt.prefs_open = false;
                }
                tx.focus("director-input", false);
                tx.instant();
            },
        )
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
    } else {
        el().key("agent-options")
            .label("请先在画布中选中节点")
            .role("button")
            .disabled(true)
            .size(inner_w, 34.)
    }
    .radius(radius::ELEMENT)
    .child(
        icon("select", 14., if has_sel { INK } else { DISABLED }).absolute(space::XS, 10.),
    )
    .child(
        caption(
            if has_sel {
                format!("引用画布中选中的 {} 个节点", s.session.selected.len())
            } else {
                "引用画布选中节点（当前未选中）".to_owned()
            },
            font::CAPTION,
            font::NORMAL,
            if has_sel { INK } else { DISABLED },
        )
        .absolute(28., 9.),
    );

    let menu = rect(space::XS, top, width, height, radius::MENU, MENU)
        .key("director-prefs")
        .role("menu")
        .label("对话发送偏好")
        .border(space::HAIR, c(EDGE_SOFT))
        .elevation(POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .on_secondary_press_local(|_: &mut Studio, _, _| {})
        .child(super::super::panel_backing(width, height))
        .child(title("对话偏好", font::CAPTION, space::SM, 10.))
        .child(
            toggle_row(
                "director-scope-images",
                "附带图片",
                if supports_vision {
                    "发送时附带引用节点的图片或封面"
                } else {
                    "当前模型不支持识图"
                },
                images_on,
                supports_vision,
                |s, tx| s.director_dispatch_composer(ComposerEvent::ToggleImages, tx),
            )
            .absolute(space::XS, 32.),
        )
        .child(
            toggle_row(
                "director-scope-tools",
                "修改建议",
                if supports_tools {
                    "允许提出新建节点或改写提示词提案"
                } else {
                    "当前模型不支持提案工具"
                },
                tools_on,
                supports_tools,
                |s, tx| s.director_dispatch_composer(ComposerEvent::ToggleTools, tx),
            )
            .absolute(space::XS, 76.),
        )
        .child(el().size(inner_w, 1.).fill(c(EDGE_SOFT)).absolute(space::XS, 120.))
        .child(sel_row.absolute(space::XS, 124.))
        .child(
            caption(scope_text, font::DETAIL, font::NORMAL, MUTED)
                .key("director-scope-summary")
                .max_w(inner_w)
                .single_line()
                .truncate_fade()
                .absolute(space::SM, 162.),
        );

    Some(
        box_at(0., 0., w, h)
            .on_wheel_any(|_, _| true)
            .on_magnify(|_: &mut Studio, _, _| true)
            .child(
                super::super::scrim(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                    if let Some(rt) = s.shell.work.slots.get_mut(&DIRECTOR_RT) {
                        rt.prefs_open = false;
                    }
                    tx.instant();
                }),
            )
            .child(menu),
    )
}

pub(super) fn skills_popover(s: &Studio, w: f32, h: f32, composer_y: f32) -> Option<El> {
    if !s
        .shell
        .work
        .slots
        .get(&DIRECTOR_RT)
        .is_some_and(|rt| rt.skills_open)
    {
        return None;
    }
    let width = (w - space::MD).clamp(220., 300.);
    let row_h = 34.;
    let visible = SKILLS.len().min(7);
    let avail_above = (composer_y - 54.).max(96.);
    let body_h = (visible as f32 * row_h).min(avail_above - 38.).max(row_h);
    let height = (34. + body_h + space::XXS).min(avail_above);
    let top = (composer_y - height - 6.).max(50.);

    let mut list = rune::col()
        .size(width - space::XS, body_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);

    for (i, name) in SKILLS.iter().enumerate() {
        let row = controls::action(
            format!("skill-{i}"),
            *name,
            width - space::XS,
            row_h,
            move |s: &mut Studio, tx| {
                if let Some(rt) = s.shell.work.slots.get_mut(&DIRECTOR_RT) {
                    rt.skills_open = false;
                }
                s.prompt_skill(Source::Director, i, tx);
            },
        )
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(icon("prompt", 14., LESS).absolute(10., 10.))
        .child(txt(*name, font::CAPTION, INK, 30., 9.));
        list = list.child(row);
    }

    let menu = rect(space::XS, top, width, height, radius::MENU, MENU)
        .key("director-skills")
        .role("menu")
        .label("创作技能模板")
        .border(space::HAIR, c(EDGE_SOFT))
        .elevation(POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .on_secondary_press_local(|_: &mut Studio, _, _| {})
        .child(super::super::panel_backing(width, height))
        .child(title("插入创作技能", font::CAPTION, space::SM, 9.))
        .child(
            controls::tool(
                "director-skills-close",
                "close",
                "关闭技能菜单",
                24.,
                24.,
                Style::Plain,
                |s: &mut Studio, tx| {
                    if let Some(rt) = s.shell.work.slots.get_mut(&DIRECTOR_RT) {
                        rt.skills_open = false;
                    }
                    tx.instant();
                },
            )
            .absolute(width - 30., 4.),
        )
        .child(list.absolute(space::XXS, 30.));

    Some(
        box_at(0., 0., w, h)
            .on_wheel_any(|_, _| true)
            .on_magnify(|_: &mut Studio, _, _| true)
            .child(
                super::super::scrim(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                    if let Some(rt) = s.shell.work.slots.get_mut(&DIRECTOR_RT) {
                        rt.skills_open = false;
                    }
                    tx.instant();
                }),
            )
            .child(menu),
    )
}

pub(super) fn mentions_popover(s: &Studio, w: f32, h: f32, composer_y: f32) -> Option<El> {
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
    let top = (composer_y - height - 6.).max(50.);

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
                    MentionKind::Audio => "wave",
                }
            };
            let badge_text = item.picker_role_label();
            let badge_w = if item.kind == MentionKind::Audio {
                96.
            } else {
                44.
            };
            let title_max_w = (width - 42. - badge_w).max(60.);
            let row_label = if item.kind == MentionKind::Audio {
                format!("引用 {}（{badge_text}）", item.title)
            } else {
                format!("引用 {}", item.title)
            };
            let row = controls::action(
                format!("mention-{id}"),
                row_label,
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
                    .max_w(title_max_w)
                    .single_line()
                    .truncate_fade(),
            )
            .child(
                caption(badge_text, font::DETAIL, font::NORMAL, MUTED)
                    .max_w(badge_w)
                    .single_line()
                    .absolute(width - space::XS - badge_w - 6., 10.),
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
    let menu = rect(space::XS, top, width, height, radius::MENU, MENU)
        .key("director-mentions")
        .role("listbox")
        .label("引用画布节点")
        .border(space::HAIR, c(EDGE_SOFT))
        .elevation(POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .on_secondary_press_local(|_: &mut Studio, _, _| {})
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
        .child(list.absolute(space::XXS, 30.));

    Some(
        box_at(0., 0., w, h)
            .child(
                super::super::scrim(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.director_dispatch_mention(MentionsEvent::Close, tx);
                }),
            )
            .child(menu),
    )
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
