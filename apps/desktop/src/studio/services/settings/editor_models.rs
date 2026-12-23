//! Stacked model list with operator-triggered discovery (`probe_catalog`,
//! `chat::models`, `plugin_models`), conservative preview selection, inline
//! add bar with modality picker, and mixed-catalog row drawer (`model_drawer.rs`).
use super::super::{Field, Form, SettingsAction, Studio, discovery, widgets};
use super::{hints, model_drawer};
use paida_feature_connect::{ConnectEvent, PickerModality};
use paida_generation::{Driver, ModelEntry, ModelModality, ModelSource, chat::ChatProtocol};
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
    let mod_tag = match m.modality {
        ModelModality::Text => "对话",
        ModelModality::Audio => "音频",
        ModelModality::Image => "生图",
        ModelModality::Video => "生视频",
    };
    let mut items: Vec<(String, Swatch, Swatch)> = vec![(mod_tag.into(), LESS, PAPER)];
    if let Some(ref tm) = m.text_model {
        let short_proto = match tm.protocol {
            ChatProtocol::ChatCompletions => "Completions",
            ChatProtocol::Responses => "Responses",
            ChatProtocol::AnthropicMessages => "Anthropic",
        };
        items.push((short_proto.into(), LESS, PAPER));
    }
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

fn discovery_preview_panel(f: &Form, w: f32) -> Option<El> {
    let dir = &f.connect_state.directory;
    if dir.entries.is_empty() {
        return None;
    }
    let filtered = dir.filtered();
    let selected_n = dir.selected.len();
    let mut panel = col()
        .key("cfg-discovery-panel")
        .w(w)
        .shrink_by(0.)
        .radius(radius::CONTROL)
        .fill(c(INPUT))
        .border(space::HAIR, c(EDGE_SOFT))
        .padding(10.)
        .gap(6.);

    panel = panel.child(
        row()
            .w((w - 20.).max(80.))
            .shrink_by(0.)
            .gap(6.)
            .items_center()
            .child(
                caption(
                    format!("{} · {} 条", dir.source.label(), filtered.len()),
                    font::DETAIL,
                    font::MEDIUM,
                    INK,
                )
                .truncate(),
            )
            .child(el().grow(1.))
            .child(widgets::soft_btn(
                "cfg-disc-all",
                "全选可导入",
                None,
                74.,
                24.,
                |s, _| {
                    let edit = change(s);
                    let _ = discovery::apply_connect_event(
                        &mut edit.connect_state,
                        &[],
                        ConnectEvent::SelectAllEligibleDirectory,
                    );
                },
            ))
            .child(widgets::solid_action(
                "cfg-disc-import",
                &format!("导入所选 ({selected_n})"),
                None,
                96.,
                24.,
                |s, _| {
                    let edit = change(s);
                    let added = edit.import_selected_discovered();
                    edit.status = if added > 0 {
                        format!("已加入 {added} 个模型（保留手动覆盖），点击「保存」生效")
                    } else {
                        "请先勾选可导入且非手动覆盖的模型".into()
                    };
                },
            ))
            .child(mini_icon(
                "cfg-disc-close".into(),
                "close",
                "关闭发现预览",
                MUTED,
                false,
                |s, _| {
                    let edit = change(s);
                    let _ = discovery::apply_connect_event(
                        &mut edit.connect_state,
                        &[],
                        ConnectEvent::ClearDirectory,
                    );
                },
            )),
    );

    let inner = (w - 20.).max(80.);
    panel = panel.child(
        row()
            .size(inner, 28.)
            .shrink_by(0.)
            .px(8.)
            .gap(6.)
            .items_center()
            .radius(radius::SMALL)
            .fill(c(PANEL))
            .border(space::HAIR, c(EDGE_SOFT))
            .child(icon("search", 12., MUTED))
            .child(
                text_input(
                    &f.discovery_query,
                    TextStyle::new(font::DETAIL, font::NORMAL),
                )
                .key("cfg-disc-search")
                .label("筛选发现结果")
                .on_edit_opt(|s: &mut Studio| {
                    let edit = s.gen_ui.editor.as_mut()?;
                    let q = edit.discovery_query.text.clone();
                    edit.connect_state.directory.set_query(q);
                    Some(&mut edit.discovery_query)
                })
                .single_line()
                .color(c(INK))
                .placeholder("筛选发现的模型…", c(PLACEHOLDER))
                .caret(c(BLUE), c(SELECTION))
                .size((inner - 30.).max(40.), 14.),
            ),
    );

    for (di, entry) in filtered.into_iter().take(16).enumerate() {
        let checked = dir.is_selected(&entry.id);
        let eid = entry.id.clone();
        let can_pick = entry.can_auto_import();
        let badge = if entry.manual_override {
            ("手动覆盖", WARNING, WARNING_BG)
        } else if !entry.has_explicit_capabilities {
            ("需手动声明", WARNING, WARNING_BG)
        } else if entry.already_configured {
            ("已配置", LESS, CARD)
        } else if let Some(mod_v) = entry.modality {
            let txt_lbl = match mod_v {
                PickerModality::Text => "对话",
                PickerModality::Audio => "音频",
                PickerModality::Image => "生图",
                PickerModality::Video => "生视频",
            };
            (txt_lbl, BLUE, ACCENT_SOFT)
        } else {
            ("未知类型", MUTED, CARD)
        };
        let row_el = row()
            .key(format!("cfg-disc-row-{di}"))
            .label(entry.display_name().to_owned())
            .button_role()
            .disabled(!can_pick)
            .a11y_selected(checked)
            .w(inner)
            .h(30.)
            .shrink_by(0.)
            .px(8.)
            .gap(6.)
            .radius(radius::SMALL)
            .fill(c(if checked { ACCENT_SOFT } else { PANEL }))
            .hover(c(if can_pick { ROW.hover } else { PANEL }))
            .items_center()
            .cursor(if can_pick {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .child(icon(
                if checked { "check" } else { "circle" },
                12.,
                if checked { BLUE } else { MUTED },
            ))
            .child(
                caption(
                    entry.display_name(),
                    font::DETAIL,
                    if checked { font::MEDIUM } else { font::NORMAL },
                    INK,
                )
                .truncate(),
            )
            .child(el().grow(1.))
            .child(widgets::muted_tag(badge.0, badge.1, badge.2))
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                let edit = change(s);
                let _ = discovery::apply_connect_event(
                    &mut edit.connect_state,
                    &[],
                    ConnectEvent::ToggleDirectoryRow(eid.clone()),
                );
                tx.instant();
            });
        panel = panel.child(row_el);
    }
    Some(panel)
}

pub(super) fn render(f: &Form, w: f32) -> El {
    let mut section = col().key("cfg-models-section").w(w).shrink_by(0.).gap(10.);

    let fetch_label = if f.profile.driver == Driver::Plugin {
        "刷新插件模型"
    } else {
        "拉取目录"
    };
    let fetch_w = if f.profile.driver == Driver::Plugin {
        98.
    } else {
        76.
    };
    let fetch_btn = row()
        .key("cfg-fetch-models")
        .label(fetch_label)
        .button_role()
        .size(fetch_w, 28.)
        .shrink_by(0.)
        .gap(4.)
        .center()
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .cursor(Cursor::Pointer)
        .child(icon("refresh", 13., LESS))
        .child(label(fetch_label, font::CAPTION, LESS))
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
    let mut header = row()
        .key("cfg-models-header")
        .w(w)
        .h(28.)
        .shrink_by(0.)
        .items_center()
        .child(caption("模型列表", font::BODY, font::MEDIUM, INK))
        .child(el().grow(1.));
    if f.profile.driver == Driver::Openai && w >= 380. {
        let proto = f
            .settings_state
            .discovery_protocol
            .unwrap_or(ChatProtocol::ChatCompletions);
        header = header
            .child(widgets::soft_btn(
                "cfg-discover-chat",
                "发现对话",
                Some("search"),
                82.,
                26.,
                move |s, tx| {
                    s.apply_connection(SettingsAction::DiscoverChat(proto), tx);
                },
            ))
            .child(el().size(6., 1.));
    }
    header = header
        .child(fetch_btn)
        .child(el().size(6., 1.))
        .child(add_btn);
    section = section.child(header);

    // Compact discovery protocol selector for OpenAI-compatible gateways
    if f.profile.driver == Driver::Openai {
        let active_proto = f
            .settings_state
            .discovery_protocol
            .unwrap_or(ChatProtocol::ChatCompletions);
        let mut proto_bar = row()
            .key("cfg-disc-proto-bar")
            .w(w)
            .h(24.)
            .shrink_by(0.)
            .gap(6.)
            .items_center();
        proto_bar = proto_bar.child(label("发现协议", font::DETAIL, MUTED));
        for (pi, (proto, name)) in [
            (ChatProtocol::ChatCompletions, "Completions"),
            (ChatProtocol::Responses, "Responses"),
            (ChatProtocol::AnthropicMessages, "Anthropic"),
        ]
        .into_iter()
        .enumerate()
        {
            let on = active_proto == proto;
            proto_bar = proto_bar.child(
                el().key(format!("cfg-disc-proto-{pi}"))
                    .label(name)
                    .button_role()
                    .a11y_selected(on)
                    .size(78., 22.)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .fill(c(if on { RAIL_ACTIVE } else { CARD }))
                    .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                    .hover(c(ROW.hover))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(caption(
                        name,
                        font::DETAIL,
                        if on { font::MEDIUM } else { font::NORMAL },
                        if on { INK } else { LESS },
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        change(s).settings_state.discovery_protocol = Some(proto);
                        tx.instant();
                    }),
            );
        }
        if w < 380. {
            proto_bar = proto_bar.child(el().grow(1.)).child(widgets::soft_btn(
                "cfg-discover-chat",
                "发现",
                Some("search"),
                56.,
                22.,
                move |s, tx| {
                    s.apply_connection(SettingsAction::DiscoverChat(active_proto), tx);
                },
            ));
        }
        section = section.child(proto_bar);
    }

    if let Some(banner) = hints::probe_banner(&f.catalog_message, f.status_hint.as_deref(), w) {
        section = section.child(banner.key("cfg-catalog-banner"));
    }

    if let Some(disc_panel) = discovery_preview_panel(f, w) {
        section = section.child(disc_panel);
    }

    // Inline add bar when `+ 添加模型` is open (ID + optional display name + modality)
    if f.adding_model {
        let input_w = (w - 102.).max(100.);
        let mut mod_pick = row().w(w).h(24.).shrink_by(0.).gap(6.).items_center();
        mod_pick = mod_pick.child(label("类型", font::DETAIL, LESS));
        for (mi, mod_v) in [
            ModelModality::Image,
            ModelModality::Video,
            ModelModality::Text,
            ModelModality::Audio,
        ]
        .into_iter()
        .enumerate()
        {
            let on = f.new_model_modality == mod_v;
            mod_pick = mod_pick.child(
                el().key(format!("cfg-new-mod-{mi}"))
                    .label(mod_v.label())
                    .button_role()
                    .a11y_selected(on)
                    .size(48., 22.)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .fill(c(if on { RAIL_ACTIVE } else { CARD }))
                    .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                    .hover(c(ROW.hover))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(caption(
                        mod_v.label(),
                        font::DETAIL,
                        if on { font::MEDIUM } else { font::NORMAL },
                        if on { INK } else { LESS },
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        change(s).new_model_modality = mod_v;
                        tx.instant();
                    }),
            );
        }
        section = section.child(
            col()
                .key("cfg-add-model-bar")
                .w(w)
                .shrink_by(0.)
                .gap(6.)
                .child(mod_pick)
                .child(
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
                                let lbl = edit.value(Field::NewModelLabel).to_owned();
                                if !id.is_empty() {
                                    edit.add_model_with(
                                        id,
                                        lbl,
                                        edit.new_model_modality,
                                        ModelSource::Manual,
                                    );
                                    edit.fields[Field::NewModel as usize] = TextEdit::new("");
                                    edit.fields[Field::NewModelLabel as usize] = TextEdit::new("");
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
                )
                .child(widgets::settings_input(
                    "cfg-add-model-label".into(),
                    &f.fields[Field::NewModelLabel as usize],
                    "显示名称（可选）",
                    "留空则沿用模型 ID",
                    w,
                    30.,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .map(|v| &mut v.fields[Field::NewModelLabel as usize])
                    },
                )),
        );
    }

    // Quick-add pills for un-added legacy catalog models returned by `probe_catalog`
    let unadded: Vec<(usize, String)> = f
        .catalog_models
        .iter()
        .enumerate()
        .filter(|(_, cm)| !f.profile.models.iter().any(|m| m.id == cm.id))
        .map(|(i, cm)| (i, cm.id.clone()))
        .collect();
    if !unadded.is_empty() {
        let mut pills = col().key("cfg-catalog-pills").w(w).shrink_by(0.).gap(5.);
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
        .key("cfg-models-table")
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
        let name_budget = (left_budget * 0.56).max(52.);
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
                "编辑能力、协议与音画参数",
                if is_editing { BLUE } else { MUTED },
                false,
                move |s, _| change(s).open_model_drawer(idx),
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
                    if is_default {
                        font::MEDIUM
                    } else {
                        font::NORMAL
                    },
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
                .child(model_drawer::render(f, m, idx, w));
        }
    }

    section.child(table)
}
