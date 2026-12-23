//! Airy stacked model list styled after Reference Screenshot 1:
//! header (`模型列表` + `↻ 拉取目录` + `+ 添加模型`), inline add/catalog bar,
//! stacked rows (`46.` tall, muted chips, `link`/`pencil`/`trash`/switch),
//! and inline capability & audio override drawer directly under the edited row.
use super::super::{Field, Form, SettingsAction, Studio, widgets};
use super::hints;
use paida_generation::{AudioControl, Capability, ModelEntry, ModelModality, ModelSource};
use paida_ui::{controls, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, TextEdit, TextStyle, Tx, col, el, row, text_input};

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

fn mini_icon(
    key: String,
    ic: &str,
    tip: &str,
    tone: Swatch,
    danger_hover: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let btn = el()
        .key(key.clone())
        .label(tip.to_owned())
        .button_role()
        .size(26., 26.)
        .shrink_by(0.)
        .radius(radius::SMALL)
        .hover(c(if danger_hover { DANGER_BG } else { ROW.hover }))
        .press(c(ROW.pressed))
        .cursor(Cursor::Pointer)
        .center()
        .child(icon(ic, 14., tone))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            run(s, tx);
            tx.instant();
        });
    paida_ui::hint::<Studio>(btn, &key, tip)
}

fn model_chips(m: &ModelEntry, budget: f32) -> El {
    let mut tags = row().gap(5.).items_center();
    let mut used = 0.0_f32;
    let mod_tag = if m.modality == ModelModality::Video {
        "生视频"
    } else {
        "生图"
    };
    let mut items: Vec<(String, Swatch, Swatch)> = vec![(mod_tag.into(), LESS, PAPER)];
    for extra in m.chip_tags() {
        if extra == "不在目录" {
            items.push((extra, WARNING, WARNING_BG));
        } else if extra == "音频开关" {
            items.push(("可切换音频".into(), LESS, PAPER));
        } else {
            items.push((extra, LESS, PAPER));
        }
    }
    for (txt_val, fg, bg) in items {
        let approx_w = txt_val
            .chars()
            .fold(12.0_f32, |a, ch| a + if ch.is_ascii() { 6.2 } else { 10.6 });
        if used + approx_w > budget {
            break;
        }
        tags = tags.child(widgets::muted_tag(&txt_val, fg, bg));
        used += approx_w + 5.;
    }
    tags
}

fn model_drawer(m: &ModelEntry, idx: usize, w: f32) -> El {
    let inner = (w - 24.).max(120.);
    let mut drawer = col()
        .key(format!("model-drawer-{idx}"))
        .w(w)
        .shrink_by(0.)
        .fill(c(INPUT))
        .padding(12.)
        .gap(8.);

    // Modality row
    let mut mod_row = row().w(inner).shrink_by(0.).gap(6.).items_center();
    mod_row = mod_row.child(label("类型", font::DETAIL, LESS).w(36.));
    for (mi, mod_val) in [ModelModality::Image, ModelModality::Video]
        .into_iter()
        .enumerate()
    {
        let on = m.modality == mod_val;
        mod_row = mod_row.child(
            el().key(format!("model-mod-{mi}"))
                .label(mod_val.label())
                .button_role()
                .a11y_selected(on)
                .size(58., 24.)
                .radius(radius::SMALL)
                .fill(c(if on { RAIL_ACTIVE } else { PANEL }))
                .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                .hover(c(ROW.hover))
                .cursor(Cursor::Pointer)
                .center()
                .child(caption(
                    mod_val.label(),
                    font::DETAIL,
                    if on { font::MEDIUM } else { font::NORMAL },
                    if on { INK } else { LESS },
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Some(model) = change(s).profile.models.get_mut(idx) {
                        model.modality = mod_val;
                    }
                    tx.instant();
                }),
        );
    }
    mod_row = mod_row.child(el().grow(1.)).child(label(
        format!("来源：{}", m.source.label()),
        font::DETAIL,
        MUTED,
    ));
    drawer = drawer.child(mod_row);

    // Capabilities grid
    drawer = drawer.child(label("声明能力", font::DETAIL, LESS));
    let cols = if inner >= 320. { 4 } else { 2 };
    let cw = ((inner - (cols - 1) as f32 * 6.) / cols as f32).max(52.);
    let mut cap_grid = col().w(inner).shrink_by(0.).gap(6.);
    let mut r = 0;
    while r * cols < Capability::ALL.len() {
        let mut line = row().w(inner).shrink_by(0.).gap(6.);
        for ci_col in 0..cols {
            let ci = r * cols + ci_col;
            if let Some(&cap) = Capability::ALL.get(ci) {
                let on = m.capabilities.contains(&cap);
                line = line.child(
                    el().key(format!("model-cap-{ci}"))
                        .label(cap.label())
                        .button_role()
                        .a11y_selected(on)
                        .size(cw, 24.)
                        .shrink_by(0.)
                        .radius(radius::SMALL)
                        .fill(c(if on { RAIL_ACTIVE } else { PANEL }))
                        .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                        .hover(c(ROW.hover))
                        .cursor(Cursor::Pointer)
                        .center()
                        .child(
                            caption(
                                cap.label(),
                                font::DETAIL,
                                if on { font::MEDIUM } else { font::NORMAL },
                                if on { INK } else { LESS },
                            )
                            .truncate(),
                        )
                        .on_press(move |s: &mut Studio, tx: &mut Tx| {
                            if let Some(model) = change(s).profile.models.get_mut(idx) {
                                if model.capabilities.contains(&cap)
                                    && model.capabilities.len() > 1
                                {
                                    model.capabilities.retain(|c| *c != cap);
                                } else if !model.capabilities.contains(&cap) {
                                    model.capabilities.push(cap);
                                }
                            }
                            tx.instant();
                        }),
                );
            }
        }
        cap_grid = cap_grid.child(line);
        r += 1;
    }
    drawer = drawer.child(cap_grid);

    // Audio control row
    drawer = drawer.child(label(
        "音画控制（仅「可切换」发送 generate_audio）",
        font::DETAIL,
        LESS,
    ));
    let aw = ((inner - 18.) / 4.).max(44.);
    let mut audio_row = row().w(inner).shrink_by(0.).gap(6.);
    for (ai, (ac, caption_text)) in [
        (AudioControl::Unknown, "未知"),
        (AudioControl::Unsupported, "不支持"),
        (AudioControl::AlwaysOn, "始终带"),
        (AudioControl::Toggle, "可切换"),
    ]
    .into_iter()
    .enumerate()
    {
        let on = m.audio_control == ac;
        audio_row = audio_row.child(
            el().key(format!("model-audio-{ai}"))
                .label(caption_text)
                .button_role()
                .a11y_selected(on)
                .size(aw, 24.)
                .shrink_by(0.)
                .radius(radius::SMALL)
                .fill(c(if on { RAIL_ACTIVE } else { PANEL }))
                .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                .hover(c(ROW.hover))
                .cursor(Cursor::Pointer)
                .center()
                .child(caption(
                    caption_text,
                    font::DETAIL,
                    if on { font::MEDIUM } else { font::NORMAL },
                    if on { INK } else { LESS },
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Some(model) = change(s).profile.models.get_mut(idx) {
                        model.audio_control = ac;
                    }
                    tx.instant();
                }),
        );
    }
    drawer.child(audio_row)
}

pub(super) fn render(f: &Form, w: f32) -> El {
    let mut section = col().w(w).shrink_by(0.).gap(10.);

    // Row header: `模型列表` left, `↻ 拉取目录` + `+ 添加模型` right
    let fetch_btn = row()
        .key("cfg-fetch-models")
        .label("拉取模型目录")
        .button_role()
        .size(80., 28.)
        .shrink_by(0.)
        .gap(4.)
        .center()
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .cursor(Cursor::Pointer)
        .child(icon("refresh", 13., LESS))
        .child(label("拉取目录", font::CAPTION, LESS))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            s.apply_connection(SettingsAction::Catalog, tx);
        });
    let add_btn = widgets::soft_btn(
        "cfg-add-model-open",
        "添加模型",
        Some("add"),
        88.,
        28.,
        |s, _| {
            let edit = change(s);
            edit.adding_model = !edit.adding_model;
        },
    );
    section = section.child(
        row()
            .w(w)
            .h(28.)
            .shrink_by(0.)
            .items_center()
            .child(caption("模型列表", font::BODY, font::MEDIUM, INK))
            .child(el().grow(1.))
            .child(fetch_btn)
            .child(el().size(6., 1.))
            .child(add_btn),
    );

    if let Some(banner) = hints::probe_banner(&f.catalog_message, f.status_hint.as_deref(), w) {
        section = section.child(banner);
    }

    // Inline add bar when `+ 添加模型` is open
    if f.adding_model {
        let input_w = (w - 102.).max(100.);
        section = section.child(
            row()
                .w(w)
                .h(34.)
                .shrink_by(0.)
                .gap(6.)
                .items_center()
                .child(
                    row()
                        .size(input_w, 32.)
                        .px(10.)
                        .items_center()
                        .radius(radius::ELEMENT)
                        .fill(c(PANEL))
                        .border(
                            space::HAIR,
                            c(if f.fields[Field::NewModel as usize].focused {
                                FIELD.focus
                            } else {
                                EDGE
                            }),
                        )
                        .child(
                            text_input(
                                &f.fields[Field::NewModel as usize],
                                TextStyle::new(font::BODY, font::NORMAL),
                            )
                            .key("cfg-add-model")
                            .label("手动添加模型 ID")
                            .on_edit_opt(|s: &mut Studio| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::NewModel as usize])
                            })
                            .single_line()
                            .color(c(INK))
                            .placeholder("输入模型 ID，如 gpt-image-1", c(PLACEHOLDER))
                            .caret(c(BLUE), c(SELECTION))
                            .size((input_w - 20.).max(40.), 16.),
                        ),
                )
                .child(widgets::solid_action(
                    "cfg-add-model-btn",
                    "添加",
                    None,
                    58.,
                    32.,
                    |s, _| {
                        let edit = change(s);
                        let id = edit.value(Field::NewModel).to_owned();
                        if !id.is_empty() {
                            edit.add_model(id, ModelSource::Manual);
                            edit.fields[Field::NewModel as usize] = TextEdit::new("");
                            edit.adding_model = false;
                        }
                    },
                ))
                .child(mini_icon(
                    "cfg-add-model-close".into(),
                    "close",
                    "收起",
                    MUTED,
                    false,
                    |s, _| change(s).adding_model = false,
                )),
        );
    }

    // Quick-add pills for un-added catalog models returned by `/models`
    let unadded: Vec<(usize, String)> = f
        .catalog_models
        .iter()
        .enumerate()
        .filter(|(_, cm)| !f.profile.models.iter().any(|m| m.id == cm.id))
        .map(|(i, cm)| (i, cm.id.clone()))
        .collect();
    if !unadded.is_empty() {
        let mut pills = col().w(w).shrink_by(0.).gap(5.);
        pills = pills.child(label(
            format!("目录返回 {} 个未添加模型（点击快速加入）", unadded.len()),
            font::DETAIL,
            MUTED,
        ));
        let mut line = row().w(w).shrink_by(0.).gap(6.);
        let mut used = 0.0_f32;
        for (ci, id) in unadded.into_iter().take(12) {
            let approx_w = (id
                .chars()
                .fold(24.0_f32, |a, ch| a + if ch.is_ascii() { 6.5 } else { 11. }))
            .clamp(56., w);
            if used > 0. && used + approx_w > w {
                pills = pills.child(line);
                line = row().w(w).shrink_by(0.).gap(6.);
                used = 0.;
            }
            let cid = id.clone();
            line = line.child(
                el().key(format!("catalog-add-{ci}"))
                    .label(format!("添加目录模型 {id}"))
                    .button_role()
                    .size(approx_w, 24.)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .fill(c(CARD))
                    .border(space::HAIR, c(EDGE_SOFT))
                    .hover(c(ROW.hover))
                    .cursor(Cursor::Pointer)
                    .px(8.)
                    .center()
                    .child(label(format!("+ {id}"), font::DETAIL, SECONDARY).truncate())
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        change(s).add_model(cid.clone(), ModelSource::Catalog);
                        tx.instant();
                    }),
            );
            used += approx_w + 6.;
        }
        pills = pills.child(line);
        section = section.child(pills);
    }

    // Stacked model rows container
    let mut table = col()
        .w(w)
        .shrink_by(0.)
        .radius(radius::CONTROL)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE_SOFT))
        .clip_rounded(radius::CONTROL);

    if f.profile.models.is_empty() {
        let note = if !f.profile.model.trim().is_empty() {
            format!("当前默认：{}", f.profile.model.trim())
        } else {
            "尚未添加模型条目".into()
        };
        table = table.child(
            row()
                .w(w)
                .h(48.)
                .shrink_by(0.)
                .px(14.)
                .items_center()
                .child(label(note, font::BODY, LESS).truncate())
                .child(el().grow(1.))
                .child(label("可拉取目录或手动添加", font::DETAIL, MUTED)),
        );
    }

    for (idx, m) in f.profile.models.iter().enumerate() {
        if idx > 0 {
            table = table.child(widgets::hairline(w, HAIRLINE));
        }
        let is_default = !f.profile.model.is_empty() && f.profile.model == m.id;
        let is_editing = f.editing_model == Some(idx);
        let right_w = 128.;
        let left_budget = (w - right_w - 40.).max(60.);
        let name_budget = (left_budget * 0.62).max(52.);
        let chip_budget = (left_budget - name_budget - 8.).max(0.);
        let actions = row()
            .gap(4.)
            .items_center()
            .shrink_by(0.)
            .child(mini_icon(
                format!("model-default-{idx}"),
                "link",
                if is_default {
                    "当前默认模型"
                } else {
                    "设为默认模型"
                },
                if is_default { BLUE } else { MUTED },
                false,
                move |s, _| change(s).toggle_default_model(idx, false),
            ))
            .child(mini_icon(
                format!("model-edit-{idx}"),
                "pencil",
                "编辑能力与音画参数",
                if is_editing { BLUE } else { MUTED },
                false,
                move |s, _| {
                    let edit = change(s);
                    edit.editing_model = if edit.editing_model == Some(idx) {
                        None
                    } else {
                        Some(idx)
                    };
                },
            ))
            .child(mini_icon(
                format!("model-remove-{idx}"),
                "trash",
                "移除模型",
                MUTED,
                true,
                move |s, _| change(s).remove_model(idx),
            ))
            .child(controls::switch(
                format!("model-toggle-{idx}"),
                if is_default {
                    "取消默认模型"
                } else {
                    "设为默认模型"
                },
                [38., 22.],
                is_default,
                true,
                move |s: &mut Studio, _| change(s).toggle_default_model(idx, true),
            ));
        let row_el = row()
            .key(format!("model-row-{idx}"))
            .w(w)
            .h(46.)
            .shrink_by(0.)
            .px(14.)
            .gap(8.)
            .items_center()
            .hover(c(HOVER_SOFT).alpha(0.35))
            .child(
                caption(
                    m.display_name(),
                    font::BODY,
                    if is_default { font::MEDIUM } else { font::NORMAL },
                    INK,
                )
                .size(
                    (m.display_name()
                        .chars()
                        .fold(4.0_f32, |a, ch| a + if ch.is_ascii() { 7.6 } else { 13.4 }))
                    .min(name_budget),
                    18.,
                )
                .truncate(),
            )
            .child(if chip_budget >= 36. {
                model_chips(m, chip_budget)
            } else {
                el().size(0., 0.)
            })
            .child(el().grow(1.))
            .child(actions);
        table = table.child(row_el);
        if is_editing {
            table = table
                .child(widgets::hairline(w, HAIRLINE))
                .child(model_drawer(m, idx, w));
        }
    }

    section.child(table)
}
