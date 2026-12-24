//! Stacked model list with operator-triggered discovery (`probe_catalog`,
//! `chat::models`, `plugin_models`), responsive non-clipping protocol bar,
//! truthful Chat / Responses / Messages labeling, and clear read-only states.
use super::super::{Field, Form, SettingsAction, Studio, discovery, widgets};
use super::hints;
use paida_feature_connect::{ConnectEvent, PickerModality};
use paida_feature_settings::{
    chat_protocol_hint, chat_protocol_short_label, resolved_discovery_path,
};
use paida_generation::{Driver, ModelEntry, ModelModality, ModelSource, chat::ChatProtocol};
use paida_ui::{controls, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, TextStyle, Tx, col, el, row, text_input};

const READONLY_TIP: &str = "部署配置为只读，请在配置文件中修改后重启拍嗒";

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

fn mini_icon(
    key: String,
    ic: &str,
    tip: &str,
    tone: Swatch,
    danger_hover: bool,
    enabled: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let btn = if enabled {
        el().key(key.clone())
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
            })
    } else {
        el().key(key.clone())
            .label(tip.to_owned())
            .disabled(true)
            .size(26., 26.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .center()
            .child(icon(ic, 14., DISABLED))
    };
    paida_ui::hint::<Studio>(btn, &key, tip)
}

fn disabled_soft_btn(key: &str, name: &str, ic: Option<&str>, w: f32, h: f32, tip: &str) -> El {
    let mut btn = row()
        .key(key.to_owned())
        .label(format!("{name}（已禁用）"))
        .disabled(true)
        .gap(5.)
        .center()
        .size(w, h)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(INPUT))
        .border(space::HAIR, c(EDGE_SOFT));
    if let Some(ic_name) = ic {
        btn = btn.child(icon(ic_name, 13., DISABLED));
    }
    btn = btn.child(caption(name, font::CAPTION, font::MEDIUM, LABEL.disabled).truncate());
    paida_ui::hint::<Studio>(btn, key, tip)
}

fn approx_text_w(text: &str) -> f32 {
    text.chars().fold(0.0_f32, |acc, ch| {
        acc + if ch.is_ascii() { 6.6 } else { 11.4 }
    })
}

fn model_chips(m: &ModelEntry, has_draft: bool, budget: f32) -> El {
    let mut tags = row().gap(4.).items_center().shrink_by(0.);
    let mut used = 0.0_f32;
    let mod_tag = match m.modality {
        ModelModality::Text => "对话",
        ModelModality::Audio => "音频",
        ModelModality::Image => "生图",
        ModelModality::Video => "生视频",
    };
    let mut items: Vec<(String, Swatch, Swatch)> = vec![(mod_tag.into(), LESS, PAPER)];
    if let Some(ref tm) = m.text_model {
        items.push((chat_protocol_short_label(tm.protocol).into(), LESS, PAPER));
    }
    if has_draft {
        items.push(("草稿".into(), WARNING, WARNING_BG));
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
        let approx_w = approx_text_w(&txt_val) + 12.;
        if used + approx_w > budget {
            break;
        }
        tags = tags.child(widgets::muted_tag(&txt_val, fg, bg));
        used += approx_w + 4.;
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
    let inner = (w - 20.).max(80.);
    let mut panel = col()
        .key("cfg-discovery-panel")
        .w(w)
        .shrink_by(0.)
        .radius(radius::CONTROL)
        .fill(c(INPUT))
        .border(space::HAIR, c(EDGE_SOFT))
        .padding(10.)
        .gap(6.);

    let title_lbl = caption(
        format!("{} · {} 条", dir.source.label(), filtered.len()),
        font::DETAIL,
        font::MEDIUM,
        INK,
    )
    .truncate();
    let select_all_btn =
        widgets::soft_btn("cfg-disc-all", "全选可导入", None, 76., 24., |s, _| {
            let edit = change(s);
            let _ = discovery::apply_connect_event(
                &mut edit.connect_state,
                &[],
                ConnectEvent::SelectAllEligibleDirectory,
            );
        });
    let import_btn = widgets::solid_action(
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
    );
    let close_btn = mini_icon(
        "cfg-disc-close".into(),
        "close",
        "关闭发现预览",
        MUTED,
        false,
        true,
        |s, _| {
            let edit = change(s);
            let _ = discovery::apply_connect_event(
                &mut edit.connect_state,
                &[],
                ConnectEvent::ClearDirectory,
            );
        },
    );

    if inner >= 360. {
        panel = panel.child(
            row()
                .w(inner)
                .shrink_by(0.)
                .gap(6.)
                .items_center()
                .child(title_lbl)
                .child(el().grow(1.))
                .child(select_all_btn)
                .child(import_btn)
                .child(close_btn),
        );
    } else {
        panel = panel
            .child(
                row()
                    .w(inner)
                    .shrink_by(0.)
                    .gap(6.)
                    .items_center()
                    .child(title_lbl)
                    .child(el().grow(1.))
                    .child(close_btn),
            )
            .child(
                row()
                    .w(inner)
                    .shrink_by(0.)
                    .gap(6.)
                    .items_center()
                    .child(select_all_btn)
                    .child(import_btn),
            );
    }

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
        let (badge, row_tip) = if entry.manual_override {
            (
                ("手动覆盖", WARNING, WARNING_BG),
                format!("{} · 已手动覆盖，跳过自动导入", entry.id),
            )
        } else if !entry.has_explicit_capabilities {
            (
                ("需手动声明", WARNING, WARNING_BG),
                format!("{} · 缺少明确能力声明，请手动添加", entry.id),
            )
        } else if entry.already_configured {
            (
                ("已配置", LESS, CARD),
                format!("{} · 已在模型列表中", entry.id),
            )
        } else if let Some(mod_v) = entry.modality {
            let txt_lbl = match mod_v {
                PickerModality::Text => "对话",
                PickerModality::Audio => "音频",
                PickerModality::Image => "生图",
                PickerModality::Video => "生视频",
            };
            ((txt_lbl, BLUE, ACCENT_SOFT), entry.id.clone())
        } else {
            (
                ("未知类型", MUTED, CARD),
                format!("{} · 未知模型类型", entry.id),
            )
        };
        let key = format!("cfg-disc-row-{di}");
        let row_el = row()
            .key(key.clone())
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
                    if can_pick { INK } else { MUTED },
                )
                .size((inner - 120.).max(40.), 15.)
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
        panel = panel.child(paida_ui::hint::<Studio>(row_el, &key, &row_tip));
    }
    Some(panel)
}

pub(super) fn render(f: &Form, w: f32, managed: bool, overlay_open: bool) -> El {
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
    let fetch_btn = if managed {
        disabled_soft_btn(
            "cfg-fetch-models",
            fetch_label,
            Some("refresh"),
            fetch_w,
            26.,
            READONLY_TIP,
        )
    } else {
        let btn = row()
            .key("cfg-fetch-models")
            .label(fetch_label)
            .button_role()
            .size(fetch_w, 26.)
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
        paida_ui::hint::<Studio>(
            btn,
            "cfg-fetch-models",
            if f.profile.driver == Driver::Plugin {
                "点击后向插件声明的相对路径发起元数据 GET 请求"
            } else {
                "点击后拉取服务模型目录（不触发生成）"
            },
        )
    };
    let add_btn = if managed {
        disabled_soft_btn(
            "cfg-add-model-open",
            "添加模型",
            Some("add"),
            84.,
            26.,
            READONLY_TIP,
        )
    } else {
        paida_ui::hint::<Studio>(
            widgets::soft_btn(
                "cfg-add-model-open",
                "添加模型",
                Some("add"),
                84.,
                26.,
                |s, _| change(s).open_add_model_drawer(),
            ),
            "cfg-add-model-open",
            "手动声明模型 ID、类型、协议与能力",
        )
    };

    let mut header = row()
        .key("cfg-models-header")
        .w(w)
        .h(28.)
        .shrink_by(0.)
        .gap(6.)
        .items_center()
        .child(caption("模型列表", font::BODY, font::MEDIUM, INK));
    if managed {
        header = header.child(hints::read_only_badge("cfg-models-readonly"));
    }
    header = header.child(el().grow(1.)).child(fetch_btn).child(add_btn);
    section = section.child(header);

    // Truthful responsive discovery protocol selector for OpenAI-compatible gateways
    if f.profile.driver == Driver::Openai {
        let active_proto = f
            .settings_state
            .discovery_protocol
            .unwrap_or(ChatProtocol::ChatCompletions);
        let discover_btn_w = if w >= 320. { 150. } else { w };
        let discover_tip = match resolved_discovery_path(f.value(Field::Address), active_proto) {
            Some(url) => {
                format!("点击后请求 GET {url}（仅拉取元数据，不自动开启生图/视频/音频能力）")
            }
            None => "按当前协议获取对话模型（仅拉取元数据，不自动开启生图/视频/音频能力）".into(),
        };
        let discover_btn = if managed {
            disabled_soft_btn(
                "cfg-discover-chat",
                "按协议获取对话模型",
                Some("search"),
                discover_btn_w,
                26.,
                READONLY_TIP,
            )
        } else {
            paida_ui::hint::<Studio>(
                widgets::soft_btn(
                    "cfg-discover-chat",
                    "按协议获取对话模型",
                    Some("search"),
                    discover_btn_w,
                    26.,
                    move |s, tx| {
                        s.apply_connection(SettingsAction::DiscoverChat(active_proto), tx);
                    },
                ),
                "cfg-discover-chat",
                &discover_tip,
            )
        };

        let mut chips = row().gap(5.).items_center().shrink_by(0.);
        chips = chips.child(label("发现协议", font::DETAIL, MUTED).shrink_by(0.));
        let chip_budget = ((w - 58. - 10.) / 3.).max(44.);
        for (pi, (proto, target_w)) in [
            (ChatProtocol::ChatCompletions, 48.0_f32),
            (ChatProtocol::Responses, 74.0_f32),
            (ChatProtocol::AnthropicMessages, 70.0_f32),
        ]
        .into_iter()
        .enumerate()
        {
            let name = chat_protocol_short_label(proto);
            let on = active_proto == proto;
            let cw = target_w.min(chip_budget);
            let key = format!("cfg-disc-proto-{pi}");
            let tip = if managed {
                READONLY_TIP.to_owned()
            } else {
                match resolved_discovery_path(f.value(Field::Address), proto) {
                    Some(url) => format!("{} · 发现请求：{url}", chat_protocol_hint(proto)),
                    None => chat_protocol_hint(proto).to_owned(),
                }
            };
            let chip = if managed {
                el().key(key.clone())
                    .label(format!("{name}（只读）"))
                    .disabled(true)
                    .a11y_selected(on)
                    .size(cw, 24.)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .fill(c(if on { CARD } else { PANEL }))
                    .border(space::HAIR, c(EDGE_SOFT))
                    .center()
                    .child(
                        caption(
                            name,
                            font::DETAIL,
                            if on { font::MEDIUM } else { font::NORMAL },
                            if on { MUTED } else { DISABLED },
                        )
                        .truncate(),
                    )
            } else {
                el().key(key.clone())
                    .label(format!("{name} 协议"))
                    .button_role()
                    .a11y_selected(on)
                    .size(cw, 24.)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .fill(c(if on { RAIL_ACTIVE } else { CARD }))
                    .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                    .hover(c(ROW.hover))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(
                        caption(
                            name,
                            font::DETAIL,
                            if on { font::MEDIUM } else { font::NORMAL },
                            if on { INK } else { LESS },
                        )
                        .truncate(),
                    )
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        change(s).settings_state.discovery_protocol = Some(proto);
                        tx.instant();
                    })
            };
            chips = chips.child(paida_ui::hint::<Studio>(chip, &key, &tip));
        }

        // Single clean bar on wide cards; wraps cleanly to 2 compact rows at 840x560 / 932x620
        let proto_bar = if w >= 456. {
            row()
                .key("cfg-disc-proto-bar")
                .w(w)
                .h(26.)
                .shrink_by(0.)
                .gap(8.)
                .items_center()
                .child(chips)
                .child(el().grow(1.))
                .child(discover_btn)
        } else {
            let mut action_row = row()
                .key("cfg-disc-action-row")
                .w(w)
                .h(26.)
                .shrink_by(0.)
                .gap(8.)
                .items_center()
                .child(discover_btn);
            if w >= 290. {
                action_row = action_row.child(
                    label("仅拉取元数据", font::DETAIL, MUTED)
                        .size((w - discover_btn_w - 8.).max(40.), 14.)
                        .truncate(),
                );
            }
            col()
                .key("cfg-disc-proto-bar")
                .w(w)
                .shrink_by(0.)
                .gap(6.)
                .child(chips.w(w).h(24.))
                .child(action_row)
        };
        section = section.child(proto_bar);
    }

    if let Some(banner) = hints::probe_banner(&f.catalog_message, f.status_hint.as_deref(), w) {
        section = section.child(banner.key("cfg-catalog-banner"));
    }

    if !managed && let Some(disc_panel) = discovery_preview_panel(f, w) {
        section = section.child(disc_panel);
    }

    // Quick-add pills for un-added legacy catalog models returned by `probe_catalog`
    if !managed {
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
                let approx_w = (approx_text_w(&id) + 22.).clamp(56., w);
                if used > 0. && used + approx_w > w {
                    pills = pills.child(line);
                    line = row().w(w).shrink_by(0.).gap(6.);
                    used = 0.;
                }
                let cid = id.clone();
                let key = format!("catalog-add-{ci}");
                let pill = el()
                    .key(key.clone())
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
                    });
                line = line.child(paida_ui::hint::<Studio>(pill, &key, &id));
                used += approx_w + 6.;
            }
            pills = pills.child(line);
            section = section.child(pills);
        }
    }

    // Stacked model rows container
    let mut table = col()
        .key("cfg-models-table")
        .w(w)
        .shrink_by(0.)
        .radius(radius::CONTROL)
        .fill(c(if managed { INPUT } else { PANEL }))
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
                .child(label(
                    if managed {
                        "由部署配置声明"
                    } else {
                        "可拉取目录或手动添加"
                    },
                    font::DETAIL,
                    MUTED,
                )),
        );
    }

    for (idx, m) in f.profile.models.iter().enumerate() {
        if idx > 0 {
            table = table.child(widgets::hairline(w, HAIRLINE));
        }
        let is_default = !f.profile.model.is_empty() && f.profile.model == m.id;
        let is_editing = f.editing_model == Some(idx);
        let has_draft = f.has_model_draft(&m.id);
        let right_w = if managed { 126. } else { 130. };
        let left_budget = (w - right_w - 36.).max(60.);
        let raw_name_w = m
            .display_name()
            .chars()
            .fold(4.0_f32, |a, ch| a + if ch.is_ascii() { 7.6 } else { 13.4 });
        let name_w = raw_name_w.min((left_budget * 0.52).max(52.));
        let chip_budget = (left_budget - name_w - 8.).max(0.);
        let default_key = if overlay_open && is_editing {
            format!("model-default-bg-{idx}")
        } else {
            format!("model-default-{idx}")
        };
        let actions = if managed {
            row()
                .gap(4.)
                .items_center()
                .shrink_by(0.)
                .child(if is_default {
                    widgets::muted_tag("默认", LESS, CARD)
                } else {
                    el().size(26., 26.)
                })
                .child(mini_icon(
                    format!("model-edit-{idx}"),
                    "eye",
                    "查看模型参数（只读）",
                    MUTED,
                    false,
                    true,
                    move |s, _| change(s).open_model_drawer(idx),
                ))
                .child(mini_icon(
                    format!("model-remove-{idx}"),
                    "trash",
                    READONLY_TIP,
                    DISABLED,
                    false,
                    false,
                    |_: &mut Studio, _| {},
                ))
                .child(controls::switch(
                    format!("model-toggle-{idx}"),
                    if is_default {
                        "默认模型（只读）"
                    } else {
                        "非默认模型（只读）"
                    },
                    [38., 22.],
                    is_default,
                    false,
                    |_: &mut Studio, _| {},
                ))
        } else {
            row()
                .gap(4.)
                .items_center()
                .shrink_by(0.)
                .child(mini_icon(
                    default_key,
                    "link",
                    if is_default {
                        "当前默认模型"
                    } else {
                        "设为默认模型"
                    },
                    if is_default { BLUE } else { MUTED },
                    false,
                    true,
                    move |s, _| change(s).toggle_default_model(idx, false),
                ))
                .child(mini_icon(
                    format!("model-edit-{idx}"),
                    "pencil",
                    "编辑能力、协议与音画参数",
                    if is_editing { BLUE } else { MUTED },
                    false,
                    true,
                    move |s, _| change(s).open_model_drawer(idx),
                ))
                .child(mini_icon(
                    format!("model-remove-{idx}"),
                    "trash",
                    "移除模型",
                    MUTED,
                    true,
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
                ))
        };
        let label_key = format!("model-label-{idx}");
        let label_tip = if m.label.trim().is_empty() || m.label.trim() == m.id {
            m.id.clone()
        } else {
            format!("{}（{}）", m.display_name(), m.id)
        };
        let name_el = caption(
            m.display_name(),
            font::BODY,
            if is_default {
                font::MEDIUM
            } else {
                font::NORMAL
            },
            if managed { SECONDARY } else { INK },
        )
        .key(label_key.clone())
        .size(name_w, 18.)
        .truncate();
        let row_el = row()
            .key(format!("model-row-{idx}"))
            .w(w)
            .h(46.)
            .shrink_by(0.)
            .px(12.)
            .gap(8.)
            .items_center()
            .hover(c(if managed { INPUT } else { HOVER_SOFT }).alpha(0.35))
            .child(paida_ui::hint::<Studio>(name_el, &label_key, &label_tip))
            .child(if chip_budget >= 34. {
                model_chips(m, has_draft, chip_budget)
            } else {
                el().size(0., 0.)
            })
            .child(el().grow(1.))
            .child(actions);
        table = table.child(row_el);
    }

    section.child(table)
}
