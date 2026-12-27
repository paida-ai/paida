//! Director menus shared between floating and pinned conversations.
use super::chat::{
    DIRECTOR_COMPOSER, DIRECTOR_MENTIONS, DIRECTOR_RT, active_mode, mention_candidates, ref_scope,
};
use super::*;
use hub::{SKILLS, Source};
use paida_feature_composer_input::{ComposerEvent, ComposerMode};
use paida_feature_mentions::{MentionKind, MentionsEvent};
use paida_ui::appearance::Elevation;

fn level_selector(choices: &[String], selected: Option<&str>, width: f32, viewport: f32) -> El {
    let columns = (choices.len() + 1).min(4);
    let gap = space::XXS;
    let cell = (width - gap * (columns - 1) as f32) / columns as f32;
    let mut rows = rune::col().w(width).gap(gap).shrink_by(0.);
    let mut line = rune::row().w(width).gap(gap).shrink_by(0.);
    for index in 0..=choices.len() {
        let value = index.checked_sub(1).map(|n| choices[n].clone());
        let name = super::model_menu::level_label(value.as_deref()).to_owned();
        let active = selected == value.as_deref();
        let key = format!("director-reasoning-{index}");
        let desc = if index == 0 {
            "默认，使用服务端的推理设置".to_owned()
        } else {
            format!("思考强度 {name}")
        };
        let button = controls::action(
            key.clone(),
            desc.clone(),
            cell,
            metrics::HIT,
            move |s: &mut Studio, tx| {
                s.director_dispatch_composer(ComposerEvent::ChooseReasoning(value.clone()), tx);
            },
        )
        .radius(radius::ELEMENT)
        .a11y_selected(active)
        .fill(c(if active { ACTION.normal } else { SLOT }))
        .hover(c(if active { ACTION.hover } else { ROW.hover }))
        .press(c(if active { ACTION.pressed } else { ROW.pressed }))
        .center()
        .child(
            caption(
                name,
                font::CAPTION,
                font::MEDIUM,
                if active { ON_PRIMARY } else { LESS },
            )
            .max_w(cell - space::XS)
            .single_line()
            .truncate_fade(),
        );
        line = line.child(paida_ui::hint::<Studio>(button, &key, &desc));
        if (index + 1) % columns == 0 || index == choices.len() {
            rows = rows.child(line);
            line = rune::row().w(width).gap(gap).shrink_by(0.);
        }
    }
    let group = rune::col()
        .key("director-reasoning-levels")
        .label("思考强度")
        .size(width, viewport)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT)
        .child(rows);
    rune::col()
        .w(width)
        .gap(space::XS)
        .child(caption("思考强度", font::CAPTION, font::MEDIUM, LESS).h(16.))
        .child(group)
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
    let levels = model
        .map(|m| m.reasoning_levels.as_slice())
        .unwrap_or_default();
    let rows = (levels.len() + 1).div_ceil(4).min(2);
    let visible_rows = if composer_y < 358. { 1 } else { rows };
    let viewport = metrics::HIT * visible_rows as f32 + space::XXS * (visible_rows - 1) as f32;
    let shift = if levels.is_empty() {
        0.
    } else {
        viewport + 16. + space::SM + space::XS
    };
    // Position every control below the optional selector from one origin.
    let options_y = 32. + shift;
    let height = options_y + 154.;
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
    .child(icon("select", 14., if has_sel { INK } else { DISABLED }).absolute(space::XS, 10.))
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

    let mut menu = rect(space::XS, top, width, height, radius::MENU, MENU)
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
            .absolute(space::XS, options_y),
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
            .absolute(space::XS, options_y + 44.),
        )
        .child(
            el().size(inner_w, 1.)
                .fill(c(EDGE_SOFT))
                .absolute(space::XS, options_y + 88.),
        )
        .child(sel_row.absolute(space::XS, options_y + 92.))
        .child(
            paida_ui::hint::<Studio>(
                caption(scope_text, font::DETAIL, font::NORMAL, MUTED)
                    .key("director-scope-summary")
                    .max_w(inner_w)
                    .single_line()
                    .truncate_fade(),
                "director-scope-summary",
                &super::context::scope_hint(s, scope),
            )
            .absolute(space::SM, options_y + 130.),
        );

    if !levels.is_empty() {
        menu = menu.child(
            level_selector(
                levels,
                state.and_then(|c| c.reasoning_level()),
                inner_w,
                viewport,
            )
            .absolute(space::XS, 32.),
        );
    }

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
