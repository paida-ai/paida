//! The text-card and assistant model pickers share one model/strength UI.
//! Only the wire value is stored. Localized names are presentation only.
use super::chat::{DIRECTOR_COMPOSER, DIRECTOR_RT, active_mode};
use super::*;
use crate::studio::panel::NodePopover;
use paida_feature_composer_input::{ComposerMode, ModelChoice};
use paida_kernel::Rect;
use paida_ui::{appearance::Elevation, glyph::scaled};
use rune::{TextStyle, col, row, text_input};
use std::time::Duration;

mod keyboard;

const PAD: f32 = space::XXS;
const GAP: f32 = space::XXS;
const ROW_H: f32 = metrics::ROW;
const STEP: f32 = ROW_H + GAP;

pub(in crate::studio) fn level_label(level: Option<&str>) -> &str {
    match level {
        None => "默认",
        Some("low") => "低",
        Some("medium") => "中",
        Some("high") => "高",
        Some("max") => "最大",
        Some("minimal") => "最低",
        Some("xhigh") => "极高",
        Some(other) => other,
    }
}

#[derive(Clone, Copy)]
enum Target {
    Director,
    Node(Id),
}

impl Target {
    fn key(self, suffix: &str) -> String {
        let surface = match self {
            Self::Director => "director",
            Self::Node(_) => "node",
        };
        format!("{surface}-{suffix}")
    }

    fn is_open(self, s: &Studio) -> bool {
        match self {
            Self::Director => s
                .shell
                .work
                .slots
                .get(&DIRECTOR_RT)
                .is_some_and(|rt| rt.strength_open),
            Self::Node(_) => s.draft.strength_open,
        }
    }

    fn show(self, s: &mut Studio, open: bool, tx: &mut Tx) {
        if self.is_open(s) == open {
            return;
        }
        match self {
            Self::Director => {
                s.shell
                    .work
                    .slots
                    .get_or_default(&DIRECTOR_RT)
                    .strength_open = open
            }
            Self::Node(_) => s.draft.strength_open = open,
        }
        if open
            && let Some((model, Some(level))) = self.current(s)
            && let Some(index) = model.reasoning_levels.iter().position(|v| *v == level)
        {
            tx.scroll_into_view(self.key(&format!("strength-opt-{index}")));
        }
        s.shell.clear_hints();
        tx.instant();
    }

    fn close(self, s: &mut Studio, tx: &mut Tx) {
        match self {
            Self::Director => s.director_dispatch_composer(ComposerEvent::ClosePicker, tx),
            Self::Node(_) => s.draft.close_popover(),
        }
        tx.instant();
    }

    fn model(self, s: &mut Studio, service: &str, model: &str, tx: &mut Tx) {
        match self {
            Self::Director => s.director_dispatch_composer(
                ComposerEvent::SelectModel {
                    service_id: service.to_owned(),
                    model_id: model.to_owned(),
                },
                tx,
            ),
            Self::Node(id) => {
                if s.draft.owner != Some(id) {
                    return;
                }
                // Reselecting the default must keep its current (possibly inherited) level.
                let level = self
                    .current(s)
                    .filter(|(current, _)| current.matches(service, model))
                    .and_then(|(_, level)| level);
                let prefs = s.draft.prefs_mut(id);
                prefs.reasoning_level = level;
                prefs.service_id = Some(service.to_owned());
                prefs.model_id = Some(model.to_owned());
                s.draft.close_popover();
            }
        }
    }

    fn choose(
        self,
        s: &mut Studio,
        service: &str,
        model: &str,
        value: Option<String>,
        tx: &mut Tx,
    ) {
        match self {
            Self::Director => {
                let still_current = s
                    .shell
                    .work
                    .slots
                    .get(&DIRECTOR_COMPOSER)
                    .and_then(|state| state.active_model())
                    .is_some_and(|m| m.matches(service, model));
                if still_current {
                    s.director_dispatch_composer(ComposerEvent::ChooseReasoning(value), tx);
                }
            }
            Self::Node(id) if s.draft.owner == Some(id) => {
                let prefs = s.draft.prefs_mut(id);
                prefs.service_id = Some(service.to_owned());
                prefs.model_id = Some(model.to_owned());
                prefs.reasoning_level = value;
            }
            Self::Node(_) => {}
        }
        self.close(s, tx);
    }

    fn current(self, s: &Studio) -> Option<(ModelChoice, Option<String>)> {
        match self {
            Self::Director => {
                let c = s.shell.work.slots.get(&DIRECTOR_COMPOSER)?;
                Some((
                    c.active_model()?.clone(),
                    c.reasoning_level().map(str::to_owned),
                ))
            }
            Self::Node(id) => {
                let (models, idx) = s.writing_models(id);
                let m = models.get(idx)?;
                Some((m.clone(), s.writing_level(id, m).map(str::to_owned)))
            }
        }
    }
}

impl Studio {
    pub(in crate::studio) fn writing_catalogue_revision(&self) -> u64 {
        context::services_signature(self)
    }
    pub(in crate::studio) fn writing_models(&self, id: Id) -> (Vec<ModelChoice>, usize) {
        let (models, default) = context::chat_models(self);
        let prefs = self.draft.prefs_for(id);
        let index = prefs
            .and_then(|p| {
                let pair = (p.service_id.as_deref()?, p.model_id.as_deref()?);
                models.iter().position(|m| m.matches(pair.0, pair.1))
            })
            .or_else(|| ModelChoice::preferred_index(&models, default.as_deref()))
            .unwrap_or_default();
        (models, index)
    }

    pub(in crate::studio) fn writing_level(&self, id: Id, model: &ModelChoice) -> Option<&str> {
        if let Some(prefs) = self.draft.prefs_for(id)
            && let (Some(sid), Some(mid)) = (prefs.service_id.as_deref(), prefs.model_id.as_deref())
        {
            return prefs.reasoning_level.as_deref().filter(|v| {
                model.matches(sid, mid) && model.reasoning_levels.iter().any(|level| level == *v)
            });
        }
        // Until a card makes its own choice it follows the same model in chat.
        let c = self.shell.work.slots.get(&DIRECTOR_COMPOSER)?;
        if c.active_model()?
            .matches(&model.service_id, &model.model_id)
        {
            c.reasoning_level()
                .filter(|v| model.reasoning_levels.iter().any(|level| level == *v))
        } else {
            None
        }
    }

    pub(in crate::studio) fn text_model_tooltip(
        &self,
        verb: &str,
        model: Option<&ModelChoice>,
        level: Option<&str>,
        name: &str,
    ) -> String {
        if model.is_some_and(|m| !m.reasoning_levels.is_empty()) {
            format!("{verb} · {name} · 思考强度 {}", level_label(level))
        } else {
            format!("{verb} · {name}")
        }
    }

    pub(in crate::studio) fn writing_model_menu(
        &self,
        id: Id,
        anchor: [f32; 2],
        bounds: [f32; 4],
    ) -> El {
        let (models, index) = self.writing_models(id);
        let selected = models.get(index);
        let level = selected.and_then(|m| self.writing_level(id, m));
        render(
            self,
            Target::Node(id),
            &models,
            selected,
            level,
            anchor,
            bounds,
        )
    }
}

pub(super) fn director(s: &Studio, w: f32, h: f32, panel: Rect, t: f32) -> Option<El> {
    let state = s.shell.work.slots.get(&DIRECTOR_COMPOSER)?;
    if !state.picker_open() || state.confirm_open() || active_mode(s) != ComposerMode::Chat {
        return None;
    }
    let [x, y, width, height] = panel.to_array();
    let (_, input_h) = super::composer_metrics(true, height);
    let inset = if width - 10. >= 360. {
        space::MD
    } else {
        space::XS
    };
    let bottom = if input_h >= 144. {
        space::MD
    } else {
        space::XS
    };
    let right = x + width - 5. - inset - metrics::HIT - space::XS;
    let anchor_x = (right - metrics::TEXT_PICKER_WIDTH).max(x + space::XS);
    let anchor_y = y + height - space::XL - bottom - metrics::HIT + space::LG * (1. - t);
    let menu = render(
        s,
        Target::Director,
        state.models(),
        state.active_model(),
        state.reasoning_level(),
        [anchor_x, anchor_y],
        [
            space::XS,
            metrics::TITLE_BAR + space::XS,
            w - space::XS,
            h - space::XS,
        ],
    );
    Some(
        box_at(0., 0., w, h)
            .child(
                super::super::scrim(w, h)
                    .key("dismiss-director-models")
                    .on_press(|s: &mut Studio, tx: &mut Tx| Target::Director.close(s, tx))
                    .on_secondary_press_local(|s: &mut Studio, _, tx| {
                        Target::Director.close(s, tx)
                    }),
            )
            .child(menu),
    )
}

// When a side would be clipped, flip. In a narrow lane between the canvas
// and a fixed assistant, present the choices in place with a back action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Inside,
}

fn placement(parent: Rect, left: f32, right: f32, prefer_left: bool) -> Side {
    let fits_left = parent.x - left >= metrics::THINKING_WIDTH + GAP;
    let fits_right = right - parent.x - parent.width >= metrics::THINKING_WIDTH + GAP;
    if fits_left && (prefer_left || !fits_right) {
        Side::Left
    } else if fits_right {
        Side::Right
    } else {
        Side::Inside
    }
}

fn item(
    s: &Studio,
    target: Target,
    idx: usize,
    model: &ModelChoice,
    selected: bool,
    show_provider: bool,
    width: f32,
) -> El {
    let sid = model.service_id.clone();
    let mid = model.model_id.clone();
    let text_w = (width
        - 2. * space::SM
        - font::SECTION
        - space::XS
        - if selected {
            font::SECTION + space::XS
        } else {
            0.
        })
    .max(20.);
    let mut info = col().w(text_w).items_start().child(
        caption(model.display_model(), font::BODY, font::MEDIUM, INK)
            .single_line()
            .max_w(text_w)
            .truncate_fade(),
    );
    if show_provider {
        info = info.child(
            label(model.display_service(), font::DETAIL, LESS)
                .max_w(text_w)
                .single_line()
                .truncate_fade(),
        );
    }
    let mut inner = row()
        .size(width, ROW_H)
        .px(space::SM)
        .gap(space::XS)
        .items_center()
        .child(
            super::composer::provider_mark_for_service(s, &sid, &mid, font::SECTION).shrink_by(0.),
        )
        .child(info);
    if selected {
        inner = inner.child(scaled("check", font::SECTION, INK).shrink_by(0.));
    }
    let key = target.key(&format!("model-opt-{idx}"));
    let mut abilities = vec![];
    if model.supports_vision {
        abilities.push("识图");
    }
    if model.supports_tools {
        abilities.push("修改建议");
    }
    if !model.reasoning_levels.is_empty() {
        abilities.push("思考强度");
    }
    if abilities.is_empty() {
        abilities.push("纯文本");
    }
    let desc = format!(
        "{} · {} · {}",
        model.display_model(),
        model.display_service(),
        abilities.join(" / ")
    );
    let button = controls::action(&key, &desc, width, ROW_H, move |s: &mut Studio, tx| {
        target.model(s, &sid, &mid, tx);
    })
    .role("menuitem")
    .a11y_selected(selected)
    .shrink_by(0.)
    .radius(radius::ELEMENT)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .child(inner);
    let button = if selected {
        button.fill(c(ROW.active)).hover(c(HOVER))
    } else {
        button
    };
    // Crossed rows must not collapse the flyout during a diagonal pointer trip.
    button
        .hover_delays(Duration::from_secs_f32(duration::HOVER), Duration::ZERO)
        .on_hover_change(move |s: &mut Studio, over, tx| {
            if over {
                target.show(s, false, tx);
            }
            s.hints().enter(&key, &desc, over);
            tx.wake_after(Duration::ZERO);
            tx.instant();
        })
}

fn menu_box(key: &str, desc: &str, r: Rect) -> El {
    rect(r.x, r.y, r.width, r.height, radius::MENU, MENU)
        .key(key.to_owned())
        .role("menu")
        .label(desc.to_owned())
        .border(space::HAIR, c(EDGE_SOFT))
        .elevation(POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .child(super::super::panel_backing(r.width, r.height))
}

fn strength_row(target: Target, level: Option<&str>, width: f32, open: bool, side: Side) -> El {
    let current = level_label(level);
    let inner = row()
        .size(width, ROW_H)
        .px(space::SM)
        .gap(space::XS)
        .items_center()
        .child(scaled("thinking", font::SECTION, INK))
        .child(label("思考强度", font::BODY, INK).single_line())
        .child(el().grow(1.))
        .child(
            label(current, font::BODY, LESS)
                .single_line()
                .truncate_fade()
                .max_w((width - 140.).max(28.)),
        )
        .child(scaled("right", metrics::LABEL_ICON, LESS).shrink_by(0.));
    let trigger = controls::action(
        target.key("strength"),
        format!("思考强度，当前{current}"),
        width,
        ROW_H,
        move |s: &mut Studio, tx| {
            target.show(s, true, tx);
            tx.focus(target.key("strength"), false);
        },
    )
    .role("menuitem")
    .radius(radius::ELEMENT)
    .a11y_selected(open)
    .hover(c(SUBMENU.hover))
    .press(c(SUBMENU.pressed))
    .on_pointer_move_local(move |s: &mut Studio, _, tx| {
        if side != Side::Inside {
            target.show(s, true, tx);
        }
    })
    .child(inner);
    if open {
        trigger.fill(c(ROW.active))
    } else {
        trigger
    }
}

fn options(target: Target, model: &ModelChoice, level: Option<&str>, r: Rect, inline: bool) -> El {
    let w = r.width - 2. * PAD;
    let head = if inline { STEP } else { 0. };
    let name = target.key("strength-menu");
    let mut menu = menu_box(&name, "思考强度", r);
    if inline {
        menu = menu.child(
            controls::action(
                target.key("strength-back"),
                "返回模型列表",
                w,
                ROW_H,
                move |s: &mut Studio, tx| {
                    target.show(s, false, tx);
                    tx.focus(target.key("strength"), true);
                },
            )
            .radius(radius::ELEMENT)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(
                row()
                    .size(w, ROW_H)
                    .px(space::XS)
                    .gap(space::XXS)
                    .items_center()
                    .child(scaled("left", metrics::LABEL_ICON, LESS))
                    .child(caption("思考强度", font::BODY, font::MEDIUM, INK)),
            )
            .absolute(PAD, PAD),
        );
    }
    let mut choices = col()
        .size(w, r.height - head - 2. * PAD)
        .key(target.key("strength-list"))
        .gap(GAP)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);
    for (index, value) in model.reasoning_levels.iter().enumerate() {
        let selected = level == Some(value.as_str());
        let text = level_label(Some(value));
        let desc = if selected {
            format!("{text}，已选中，再次选择恢复默认")
        } else {
            format!("思考强度 · {text}")
        };
        let value = (!selected).then(|| value.clone());
        let sid = model.service_id.clone();
        let mid = model.model_id.clone();
        let option = target.key(&format!("strength-opt-{index}"));
        let mut button = controls::action(&option, &desc, w, ROW_H, move |s: &mut Studio, tx| {
            target.choose(s, &sid, &mid, value.clone(), tx);
        })
        .role("menuitemradio")
        .a11y_selected(selected)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed));
        let mut inner = row()
            .size(w, ROW_H)
            .px(space::SM)
            .gap(space::XS)
            .items_center()
            .child(
                label(text, font::BODY, INK)
                    .single_line()
                    .max_w((w - 52.).max(36.))
                    .truncate_fade(),
            );
        if selected {
            button = button.fill(c(ROW.active)).hover(c(HOVER));
            inner = inner
                .child(el().grow(1.))
                .child(scaled("check", font::SECTION, INK).shrink_by(0.));
        }
        let button = button.child(inner);
        if selected || text.chars().count() > 10 {
            choices = choices.child(paida_ui::hint::<Studio>(button, &option, &desc));
        } else {
            choices = choices.child(button);
        }
    }
    menu.child(choices.absolute(PAD, PAD + head))
}

fn filtered_models<'a>(
    s: &Studio,
    models: &'a [ModelChoice],
    search: bool,
) -> Vec<&'a ModelChoice> {
    let query = if search {
        s.draft.model_search.text.trim().to_lowercase()
    } else {
        String::new()
    };
    models
        .iter()
        .filter(|model| {
            query.is_empty()
                || model.display_model().to_lowercase().contains(&query)
                || model.model_id.to_lowercase().contains(&query)
                || model.display_service().to_lowercase().contains(&query)
        })
        .collect()
}

fn render(
    s: &Studio,
    target: Target,
    models: &[ModelChoice],
    active: Option<&ModelChoice>,
    level: Option<&str>,
    [ax, ay]: [f32; 2],
    [left, top, right, bottom]: [f32; 4],
) -> El {
    let writing = matches!(target, Target::Node(_));
    let search = writing && models.len() > 1;
    let filtered = filtered_models(s, models, search);
    let expandable = active.filter(|m| !m.reasoning_levels.is_empty());
    let open = expandable.is_some() && target.is_open(s);
    let width = metrics::TEXT_PICKER_WIDTH.min((right - left).max(168.));
    let inner = width - 2. * PAD;
    let head = if search { metrics::HIT + space::XS } else { 0. };
    let footer = space::XS + metrics::HIT + if expandable.is_some() { STEP } else { 0. };
    let fixed = 2. * PAD + footer + head;
    let max_body = ((ay - top - space::XS - fixed).min(bottom - top - fixed)).max(ROW_H);
    let body_h = (STEP * filtered.len().max(1) as f32 - GAP).min(max_body);
    let height = fixed + body_h;
    let x = ax.clamp(left, (right - width).max(left));
    let y = (ay - height - space::XS).clamp(top, (bottom - height).max(top));
    let parent = Rect::new(x, y, width, height);
    let side = placement(parent, left, right, !writing);
    let main_key = if writing {
        "node-model-popover"
    } else {
        "director-models"
    };
    let mut menu = menu_box(main_key, "选择文本模型", parent);
    if search {
        let edit = text_input(
            &s.draft.model_search,
            TextStyle::new(font::BODY, font::NORMAL),
        )
        .key("node-model-search")
        .label("搜索模型")
        .color(c(INK))
        .placeholder("搜索模型", c(PLACEHOLDER))
        .caret(c(BLUE), c(SELECTION))
        .on_edit(|s: &mut Studio| {
            s.draft.strength_open = false;
            &mut s.draft.model_search
        })
        .size(inner - 48., space::XL);
        menu = menu.child(
            row()
                .size(inner, metrics::HIT)
                .px(space::XS)
                .gap(space::XS)
                .radius(radius::ELEMENT)
                .items_center()
                .fill(c(INPUT))
                .hover_delays(Duration::from_secs_f32(duration::HOVER), Duration::ZERO)
                .on_hover_change(move |s: &mut Studio, over, tx| {
                    if over {
                        target.show(s, false, tx);
                    }
                })
                .child(scaled("search", metrics::LABEL_ICON, MUTED))
                .child(edit)
                .absolute(PAD, PAD),
        );
    }
    let mut list = col()
        .size(inner, body_h)
        .gap(GAP)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);
    if filtered.is_empty() {
        list = list.child(el().size(inner, ROW_H).center().child(label(
            "没有匹配的模型",
            font::BODY,
            MUTED,
        )));
    }
    let mut names = std::collections::HashSet::new();
    let duplicates = filtered.iter().any(|m| !names.insert(m.display_model()));
    for (idx, model) in filtered.into_iter().enumerate() {
        let selected = active.is_some_and(|m| m.matches(&model.service_id, &model.model_id));
        list = list.child(item(s, target, idx, model, selected, duplicates, inner));
    }
    let end = PAD + head + body_h;
    let manage = if writing {
        "node-open-text-settings"
    } else {
        "director-open-settings"
    };
    let settings = controls::action(
        manage,
        "管理服务与模型",
        inner,
        metrics::HIT,
        move |s: &mut Studio, tx| {
            target.close(s, tx);
            s.open_settings(SettingsSection::TextModels);
        },
    )
    .radius(radius::ELEMENT)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .hover_delays(Duration::from_secs_f32(duration::HOVER), Duration::ZERO)
    .on_hover_change(move |s: &mut Studio, on, tx| {
        if on {
            target.show(s, false, tx);
        }
    })
    .child(
        row()
            .size(inner, metrics::HIT)
            .px(space::SM)
            .gap(space::XS)
            .items_center()
            .child(scaled("settings", font::SECTION, LESS))
            .child(label("管理服务与模型…", font::CAPTION, LESS))
            .child(el().grow(1.))
            .child(scaled("right", metrics::LABEL_ICON, MUTED)),
    );
    menu = menu
        .child(list.absolute(PAD, PAD + head))
        .child(
            el().size(inner, space::HAIR)
                .fill(c(EDGE_SOFT))
                .absolute(PAD, end + GAP),
        )
        .child(settings.absolute(PAD, end + space::XS));
    let Some(model) = expandable else {
        return menu;
    };
    let trigger_y = height - PAD - ROW_H;
    menu = menu.child(strength_row(target, level, inner, open, side).absolute(PAD, trigger_y));
    // Keep the trigger at a stable path when opening and closing a side menu.
    // A remounted hovered row would immediately re-open after Escape.
    let stack = box_at(0., 0., right, bottom).child(menu);
    if !open {
        return stack;
    }
    let inline = side == Side::Inside;
    let child_width = if inline {
        width
    } else {
        metrics::THINKING_WIDTH
    };
    let child_x = match side {
        Side::Left => x - GAP - child_width,
        Side::Right => x + width + GAP,
        Side::Inside => x,
    };
    let requested =
        STEP * model.reasoning_levels.len() as f32 + PAD + if inline { STEP } else { 0. };
    let child_h = requested.min((bottom - top).max(STEP * 2.));
    let child_y = (y + height - child_h).clamp(top, (bottom - child_h).max(top));
    let sub = options(
        target,
        model,
        level,
        Rect::new(child_x, child_y, child_width, child_h),
        inline,
    );
    if inline {
        return sub;
    }
    // The non-interactive gap belongs to the submenu, so moving across the
    // small gutter won't close it or send a press to the canvas below.
    let bridge_x = if side == Side::Left {
        x - GAP
    } else {
        x + width
    };
    stack
        .child(super::super::panel_backing(GAP, child_h).absolute(bridge_x, child_y))
        .child(sub)
}
