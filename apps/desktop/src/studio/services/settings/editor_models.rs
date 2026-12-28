//! Minimal single-box model list and dashed empty state matching ADR 0008,
//! Paida Day/Night `ui/tokens`, and self-drawn `paida_ui::glyph` icons.
use super::super::{Form, SettingsAction, Studio, widgets};
use super::hints;
use paida_generation::{Driver, ModelEntry, ModelModality, ProviderKind};
use paida_ui::{controls, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{
    Cursor, El, LineCap, LineJoin, Shape, StrokeStyle, TextStyle, Tx, canvas, col, el, row, text,
};

const READONLY_TIP: &str = "部署配置为只读，请在配置文件中修改后重启拍嗒";
const EMPTY_H: f32 = 48.;
const HEADER_BTN_W: f32 = 84.;
const HEADER_BTN_H: f32 = 28.;
const ICON_BTN: f32 = 24.;
const SWITCH_W: f32 = 28.;
const SWITCH_H: f32 = 16.;
const ACTIONS_W: f32 = ICON_BTN * 3. + 4. * 2. + 8. + SWITCH_W; // 116px
const ROW_PAD_X: f32 = 12.;
const ROW_GAP: f32 = 8.;
const BADGE_GAP: f32 = 4.;
const ID_SUB_BREAKPOINT: f32 = 460.;

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

fn mono_text(v: impl Into<String>, size: f32, weight: f32, tone: Swatch) -> El {
    text(v.into())
        .font(TextStyle::new(size, weight).mono())
        .color(c(tone))
}

fn approx_text_w(text_val: &str, size: f32, mono: bool) -> f32 {
    let scale = size / 13.0;
    let ascii = if mono { 8.0 } else { 7.3 };
    let wide = 13.2;
    text_val.chars().fold(0.0_f32, |acc, ch| {
        acc + if ch.is_ascii() { ascii } else { wide } * scale
    })
}

pub(super) fn format_context_window(ctx: u64) -> String {
    if ctx >= 1_000_000 {
        let tenths = (ctx as f64 / 100_000.0).round() as u64;
        if tenths % 10 == 0 {
            format!("{}M", tenths / 10)
        } else {
            format!("{}.{}M", tenths / 10, tenths % 10)
        }
    } else if ctx >= 1_000 {
        format!("{}K", ctx / 1_000)
    } else {
        ctx.to_string()
    }
}

fn modality_pill_labels(m: &ModelEntry) -> Vec<&'static str> {
    match m.modality {
        ModelModality::Text => {
            let Some(t) = &m.text_model else {
                return Vec::new();
            };
            let mut labels = Vec::new();
            if t.supports_vision {
                labels.push("视觉");
            }
            if let Some(extra) = &t.advanced {
                if extra.supports_video {
                    labels.push("视频输入");
                }
                if extra.supports_pdf {
                    labels.push("PDF");
                }
            }
            labels
        }
        ModelModality::Image | ModelModality::Video | ModelModality::Audio => {
            m.media_modality_labels()
        }
    }
}

fn dashed_empty_border(w: f32, h: f32, r: f32) -> El {
    let x0 = 0.5_f32;
    let y0 = 0.5_f32;
    let x1 = (w - 0.5).max(1.0);
    let y1 = (h - 0.5).max(1.0);
    let cr = (r - 0.5).max(0.).min((x1 - x0) * 0.5).min((y1 - y0) * 0.5);
    let d = format!(
        "M {:.2} {:.2} H {:.2} Q {:.2} {:.2} {:.2} {:.2} V {:.2} Q {:.2} {:.2} {:.2} {:.2} H {:.2} Q {:.2} {:.2} {:.2} {:.2} V {:.2} Q {:.2} {:.2} {:.2} {:.2} Z",
        x0 + cr,
        y0,
        x1 - cr,
        x1,
        y0,
        x1,
        y0 + cr,
        y1 - cr,
        x1,
        y1,
        x1 - cr,
        y1,
        x0 + cr,
        x0,
        y1,
        x0,
        y1 - cr,
        y0 + cr,
        x0,
        y0,
        x0 + cr,
        y0,
    );
    let style = StrokeStyle::new()
        .with_cap(LineCap::Butt)
        .with_join(LineJoin::Round)
        .with_dash_array([4.0, 3.0]);
    let shape = Shape::new()
        .stroke_svg_styled(&d, space::HAIR, &style, c(EDGE))
        .view_box(w.max(1.0), h.max(1.0));
    canvas(shape).size(w, h)
}

fn empty_state(f: &Form, w: f32) -> El {
    let tip = match f.domain {
        ProviderKind::Text => "当前没有配置对话模型，添加或拉取模型后可在导演助手中使用。",
        ProviderKind::Media if f.profile.driver == Driver::Comfyui => {
            "添加模型，为它配置工作流和模型参数。"
        }
        ProviderKind::Media if f.shows_media_fallback() => {
            "可按需添加模型条目；未添加模型时使用高级设置中的默认规格与能力。"
        }
        ProviderKind::Media => "当前没有配置媒体模型，添加或拉取模型后可在画布与生成页中使用。",
    };
    el().key("cfg-models-empty")
        .size(w, EMPTY_H)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .child(dashed_empty_border(w, EMPTY_H, radius::ELEMENT).absolute(0., 0.))
        .child(
            row()
                .size(w, EMPTY_H)
                .px(14.)
                .gap(8.)
                .items_center()
                .child(icon("info", 16., MUTED).shrink_by(0.))
                .child(
                    label(tip, font::BODY, LESS)
                        .size((w - 52.).max(60.), 18.)
                        .truncate(),
                )
                .absolute(0., 0.),
        )
}

fn header_btn(
    key: &'static str,
    name: &'static str,
    ic: &'static str,
    icon_tone: Swatch,
    bg: Swatch,
    disabled: bool,
    tip: &'static str,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let btn = if disabled {
        row()
            .key(key)
            .label(format!("{name}（已禁用）"))
            .disabled(true)
            .size(HEADER_BTN_W, HEADER_BTN_H)
            .shrink_by(0.)
            .gap(5.)
            .center()
            .radius(radius::ELEMENT)
            .fill(c(INPUT))
            .border(space::HAIR, c(EDGE_SOFT))
            .child(icon(ic, 13., DISABLED))
            .child(caption(name, font::CAPTION, font::MEDIUM, LABEL.disabled).truncate())
    } else {
        row()
            .key(key)
            .label(name)
            .button_role()
            .size(HEADER_BTN_W, HEADER_BTN_H)
            .shrink_by(0.)
            .gap(5.)
            .center()
            .radius(radius::ELEMENT)
            .fill(c(bg))
            .border(space::HAIR, c(EDGE))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .child(icon(ic, 13., icon_tone))
            .child(caption(name, font::CAPTION, font::MEDIUM, INK).truncate())
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                run(s, tx);
                tx.instant();
            })
    };
    paida_ui::hint::<Studio>(btn, key, if disabled { READONLY_TIP } else { tip })
}

fn ghost_icon(
    key: String,
    ic: &'static str,
    tip: &'static str,
    danger_hover: bool,
    enabled: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let btn = if enabled {
        el().key(key.clone())
            .label(tip)
            .button_role()
            .size(ICON_BTN, ICON_BTN)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .hover(c(if danger_hover { DANGER_BG } else { ROW.hover }))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(icon(ic, 14., LESS))
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                run(s, tx);
                tx.instant();
            })
    } else {
        el().key(key.clone())
            .label(tip)
            .disabled(true)
            .size(ICON_BTN, ICON_BTN)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .center()
            .child(icon(ic, 14., DISABLED))
    };
    paida_ui::hint::<Studio>(btn, &key, tip)
}

fn micro_badge(key: String, text_val: String, h: f32, r: f32, pad_x: f32, fg: Swatch) -> El {
    el().key(key)
        .h(h)
        .px(pad_x)
        .shrink_by(0.)
        .radius(r)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE_SOFT))
        .center()
        .child(caption(text_val, font::DETAIL, font::NORMAL, fg))
}

fn collect_badges(m: &ModelEntry, idx: usize, is_default: bool, budget: f32) -> (Vec<El>, f32) {
    struct Spec {
        key: String,
        label: String,
        h: f32,
        r: f32,
        pad_x: f32,
        fg: Swatch,
    }
    let mut specs = Vec::with_capacity(4);
    if let Some(ctx) = m.text_model.as_ref().and_then(|t| t.context_window) {
        specs.push(Spec {
            key: format!("model-ctx-{idx}"),
            label: format_context_window(ctx),
            h: 20.,
            r: radius::SMALL,
            pad_x: 6.,
            fg: LESS,
        });
    }
    for (bi, tag) in modality_pill_labels(m).into_iter().enumerate() {
        let key = if bi == 0 {
            format!("model-badge-{idx}")
        } else {
            format!("model-badge-{idx}-{bi}")
        };
        specs.push(Spec {
            key,
            label: tag.to_owned(),
            h: 18.,
            r: radius::CHIP,
            pad_x: 6.,
            fg: LESS,
        });
    }
    if is_default {
        specs.push(Spec {
            key: format!("model-default-badge-{idx}"),
            label: "默认".to_owned(),
            h: 18.,
            r: radius::CHIP,
            pad_x: 5.,
            fg: MUTED,
        });
    }

    let mut out = Vec::with_capacity(specs.len());
    let mut used = 0.0_f32;
    for sp in specs {
        let est_w = approx_text_w(&sp.label, font::DETAIL, false) + sp.pad_x * 2. + 4.;
        let extra = if out.is_empty() { 0. } else { BADGE_GAP };
        if used + extra + est_w > budget {
            break;
        }
        used += extra + est_w;
        out.push(micro_badge(sp.key, sp.label, sp.h, sp.r, sp.pad_x, sp.fg));
    }
    (out, used)
}

/// Raw model metadata may also include pinned revisions and unpublished
/// drafts. List the modes the creator can actually pick on this connection.
pub(super) fn media_summary(f: &Form, m: &ModelEntry) -> String {
    let profile = &f.profile;
    let routed = profile.has_model_routes(&m.id);
    let active = m.enabled && profile.enabled;
    let mut labels = vec![];
    if !active {
        labels.push(if m.enabled {
            "连接已停用"
        } else {
            "模型已停用"
        });
    }
    if profile.driver == Driver::Comfyui && !routed {
        labels.push(if profile.workflow.is_some() {
            "沿用共享工作流"
        } else {
            "待添加工作流"
        });
    }
    if profile.driver == Driver::Tela && m.tela.is_some() {
        labels.push("H3 转换");
    }
    if active && (profile.driver != Driver::Comfyui || routed || profile.workflow.is_some()) {
        for &cap in &m.capabilities {
            if !profile.capabilities.contains(&cap)
                || routed && !profile.supports_model_route(&m.id, cap)
            {
                continue;
            }
            let label = super::workflow::purpose_name(cap);
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
    }
    if routed
        && profile.workflows.iter().any(|wf| {
            wf.model_id == m.id
                && !wf.ready()
                && !profile.workflows.iter().any(|newer| {
                    newer.model_id == m.id
                        && newer.variant_id == wf.variant_id
                        && newer.version > wf.version
                })
        })
    {
        labels.push(if labels.is_empty() {
            "仅草稿，未启用"
        } else {
            "有草稿"
        });
    }
    if labels.is_empty() {
        return "暂无可用的生成方式".into();
    }
    labels.join("  ·  ")
}

fn render_row(
    f: &Form,
    m: &ModelEntry,
    idx: usize,
    w: f32,
    row_w: f32,
    managed: bool,
    has_issue: bool,
) -> El {
    let is_default = !f.profile.model.trim().is_empty() && f.profile.model.trim() == m.id;
    let label_trimmed = m.label.trim();
    let has_distinct_label = !label_trimmed.is_empty() && label_trimmed != m.id;
    let row_inner_w = (row_w - ROW_PAD_X * 2.).max(0.);
    let comfy = f.profile.driver == Driver::Comfyui;
    let tela = f.profile.driver == Driver::Tela && m.modality.is_picture();
    let edit_w = if !comfy && !tela {
        ICON_BTN
    } else if row_inner_w < 370. {
        54.
    } else if tela {
        76.
    } else {
        100.
    };
    let left_budget = (row_inner_w - ACTIONS_W - (edit_w - ICON_BTN) - ROW_GAP * 2.).max(0.);
    let min_name_w = if left_budget >= 180. {
        68.
    } else {
        (left_budget * 0.42).min(68.)
    };
    let badge_budget = if left_budget > 48. {
        (left_budget - min_name_w - 6.).max(0.)
    } else {
        0.
    };
    let (badges, used_badges_w) = collect_badges(m, idx, is_default, badge_budget);
    let badge_gap = if badges.is_empty() { 0. } else { 6. };
    let name_area_w = (left_budget - used_badges_w - badge_gap).max(0.);

    let label_key = format!("model-label-{idx}");
    let label_tip = if has_distinct_label {
        format!("{label_trimmed}（{}）", m.id)
    } else {
        m.id.clone()
    };

    let identity = if has_distinct_label {
        let raw_lbl_w = approx_text_w(label_trimmed, font::BODY, false) + 2.;
        let raw_id_w = approx_text_w(&m.id, font::CAPTION, true) + 2.;
        let can_show_sub = w >= ID_SUB_BREAKPOINT
            && name_area_w >= 140.
            && raw_lbl_w.min(name_area_w * 0.55) + 54. <= name_area_w;
        if can_show_sub {
            let max_lbl = name_area_w - 6. - raw_id_w.min(name_area_w * 0.45);
            let lbl_w = raw_lbl_w.min(max_lbl.max(48.)).min(name_area_w);
            let id_w = raw_id_w.min((name_area_w - lbl_w - 6.).max(0.));
            let primary = caption(label_trimmed, font::BODY, font::MEDIUM, INK)
                .key(label_key.clone())
                .label(label_tip.clone())
                .size(lbl_w, 18.)
                .shrink_by(0.)
                .truncate();
            let sub = mono_text(&m.id, font::CAPTION, font::NORMAL, MUTED)
                .key(format!("model-id-sub-{idx}"))
                .size(id_w, 16.)
                .shrink_by(0.)
                .truncate();
            row()
                .gap(6.)
                .items_center()
                .shrink_by(0.)
                .child(paida_ui::hint::<Studio>(primary, &label_key, &label_tip))
                .child(sub)
        } else {
            let lbl_w = raw_lbl_w.min(name_area_w);
            let primary = caption(label_trimmed, font::BODY, font::MEDIUM, INK)
                .key(label_key.clone())
                .label(label_tip.clone())
                .size(lbl_w, 18.)
                .shrink_by(0.)
                .truncate();
            paida_ui::hint::<Studio>(primary, &label_key, &label_tip)
        }
    } else {
        let raw_id_w = approx_text_w(&m.id, font::BODY, true) + 2.;
        let primary = mono_text(&m.id, font::BODY, font::MEDIUM, INK)
            .key(label_key.clone())
            .label(label_tip.clone())
            .size(raw_id_w.min(name_area_w), 18.)
            .shrink_by(0.)
            .truncate();
        paida_ui::hint::<Studio>(primary, &label_key, &label_tip)
    };

    let mut left = row().gap(6.).items_center().shrink_by(0.).child(identity);
    if !badges.is_empty() {
        let mut badge_row = row().gap(BADGE_GAP).items_center().shrink_by(0.);
        for badge in badges {
            badge_row = badge_row.child(badge);
        }
        left = left.child(badge_row);
    }
    if m.modality != ModelModality::Text && left_budget > 0. {
        let key = format!("model-capabilities-{idx}");
        let detail = media_summary(f, m);
        let text = label(&detail, font::CAPTION, LESS)
            .key(key.clone())
            .label(detail.clone())
            .size(left_budget, space::MD)
            .shrink_by(0.)
            .truncate();
        let subtitle = if approx_text_w(&detail, font::CAPTION, false) > left_budget {
            paida_ui::hint::<Studio>(text, &key, &detail)
        } else {
            text
        };
        left = col()
            .w(left_budget)
            .shrink_by(0.)
            .gap(space::XXS)
            .child(left)
            .child(subtitle);
    }
    if !m.enabled {
        left = left.layer_opacity(0.55);
    }

    let test_enabled = f.profile.enabled && !has_issue;
    let test_tip = if has_issue {
        "服务配置文件无效，请修复后再测试连接"
    } else if !f.profile.enabled {
        "请先启用供应商再测试连接"
    } else if m.modality == ModelModality::Text && f.profile.driver != Driver::Plugin {
        "测试连接（发送最小探活对话）"
    } else {
        "测试连接（检查连通性与目录）"
    };
    let edit_tip = if f.profile.driver == Driver::Comfyui && !managed {
        "配置工作流与模型参数"
    } else if tela && !managed {
        "配置 Tela 转换、输入与输出规格"
    } else if managed {
        "查看模型参数"
    } else {
        "编辑模型参数"
    };
    let switch_key = format!("model-toggle-{idx}");
    let switch_tip = if managed {
        READONLY_TIP
    } else if m.enabled {
        "停用此模型"
    } else {
        "启用此模型"
    };
    let toggle = paida_ui::hint::<Studio>(
        controls::switch(
            switch_key.clone(),
            &format!("启用模型 {}", m.id),
            [SWITCH_W, SWITCH_H],
            m.enabled,
            !managed,
            move |s: &mut Studio, tx: &mut Tx| {
                if let Some(entry) = change(s).profile.models.get_mut(idx) {
                    entry.enabled = !entry.enabled;
                }
                s.maybe_autosave(tx);
            },
        ),
        &switch_key,
        switch_tip,
    );

    let has_workflows = f.profile.workflows.iter().any(|wf| wf.model_id == m.id);
    if !managed && has_workflows && f.confirm_remove_model.as_deref() == Some(&m.id) {
        let inner = row_w - 2. * ROW_PAD_X;
        return col()
            .key(format!("cfg-model-row-{idx}"))
            .px(ROW_PAD_X)
            .py(space::XS)
            .w(row_w)
            .gap(space::XS)
            .shrink_by(0.)
            .child(
                label(
                    format!(
                        "移除 {} 及其所有工作流版本？已保存的任务将无法再用这些版本。",
                        m.display_name()
                    ),
                    font::CAPTION,
                    WARNING,
                )
                .w(inner)
                .wrap(),
            )
            .child(
                row()
                    .w(inner)
                    .gap(space::XS)
                    .child(widgets::soft_btn(
                        "cfg-model-keep",
                        "取消",
                        None,
                        70.,
                        28.,
                        |s, _| {
                            change(s).confirm_remove_model = None;
                        },
                    ))
                    .child(widgets::soft_btn(
                        "cfg-model-confirm-remove",
                        "确认移除",
                        None,
                        88.,
                        28.,
                        move |s, tx| {
                            if s.session.services.managed || s.session.services.issue.is_some() {
                                return;
                            }
                            let f = change(s);
                            if f.profile
                                .models
                                .get(idx)
                                .is_some_and(|m| Some(&m.id) == f.confirm_remove_model.as_ref())
                            {
                                f.remove_model(idx);
                                s.maybe_autosave(tx);
                            }
                        },
                    )),
            );
    }
    let test_model_id = m.id.clone();
    let edit_key = format!("model-edit-{idx}");
    let open = move |s: &mut Studio, _: &mut Tx| {
        let edit = change(s);
        edit.driver_menu = false;
        edit.overflow_menu = false;
        edit.deleting = false;
        edit.open_model_modal_edit(idx);
    };
    let edit_button = if comfy || tela {
        let name = if managed {
            "查看"
        } else if edit_w < 70. {
            "配置"
        } else if tela {
            "模型参数"
        } else {
            "工作流与参数"
        };
        paida_ui::hint::<Studio>(
            controls::button(&edit_key, name, edit_w, ICON_BTN, false, true, open),
            &edit_key,
            edit_tip,
        )
    } else {
        ghost_icon(
            edit_key,
            if managed { "eye" } else { "pencil" },
            edit_tip,
            false,
            true,
            open,
        )
    };
    let actions = row()
        .gap(4.)
        .items_center()
        .shrink_by(0.)
        .child(ghost_icon(
            format!("model-test-{idx}"),
            "plug",
            test_tip,
            false,
            test_enabled,
            move |s, tx| {
                s.apply_connection(SettingsAction::TestModel(test_model_id.clone()), tx);
            },
        ))
        .child(edit_button)
        .child(ghost_icon(
            format!("model-remove-{idx}"),
            "trash",
            if managed {
                READONLY_TIP
            } else {
                "移除此模型"
            },
            true,
            !managed,
            move |s, tx| {
                if s.session.services.managed || s.session.services.issue.is_some() {
                    return;
                }
                if has_workflows {
                    let f = change(s);
                    f.confirm_remove_model = f.profile.models.get(idx).map(|m| m.id.clone());
                    return;
                }
                change(s).remove_model(idx);
                s.maybe_autosave(tx);
            },
        ))
        .child(el().size(0., 0.).shrink_by(0.))
        .child(toggle);

    let row_el = row()
        .key(format!("cfg-model-row-{idx}"))
        .w(row_w)
        .min_h(40.)
        .shrink_by(0.)
        .px(ROW_PAD_X)
        .py(8.)
        .gap(ROW_GAP)
        .items_center()
        .child(left)
        .child(el().grow(1.))
        .child(actions);

    if managed {
        row_el
    } else {
        row_el.hover(c(HOVER_SOFT).alpha(0.35))
    }
}

pub(super) fn render(f: &Form, w: f32, managed: bool, has_issue: bool) -> El {
    let mut header = row()
        .key("cfg-models-header")
        .w(w)
        .h(HEADER_BTN_H)
        .shrink_by(0.)
        .gap(8.)
        .items_center()
        .child(label("模型", font::CAPTION, LESS));
    if managed {
        header = header.child(hints::read_only_badge("cfg-models-readonly"));
    }
    header = header.child(el().grow(1.));
    let add = |s: &mut Studio, _: &mut Tx| {
        if s.session.services.managed || s.session.services.issue.is_some() {
            return;
        }
        let edit = change(s);
        edit.driver_menu = false;
        edit.overflow_menu = false;
        edit.deleting = false;
        edit.open_model_modal_new();
    };
    if f.profile.driver == Driver::Comfyui {
        if !managed {
            header = header
                .child(header_btn(
                    "cfg-pack-open",
                    "导入模型包",
                    "folder",
                    LESS,
                    PANEL,
                    false,
                    "批量导入已配置工作流的模型",
                    super::workflow::open_package,
                ))
                .child(widgets::solid_action(
                    "cfg-add-model-open",
                    "添加模型",
                    Some("add"),
                    92.,
                    HEADER_BTN_H,
                    add,
                ));
        }
    } else {
        header = header
            .child(header_btn(
                "cfg-fetch-models",
                "拉取目录",
                "refresh",
                LESS,
                PANEL,
                managed,
                "从外部服务拉取可用模型目录",
                |s, tx| {
                    let edit = change(s);
                    edit.driver_menu = false;
                    edit.overflow_menu = false;
                    edit.deleting = false;
                    s.apply_connection(SettingsAction::Catalog, tx);
                },
            ))
            .child(header_btn(
                "cfg-add-model-open",
                "添加模型",
                "add",
                INK,
                CARD,
                managed,
                "手动添加模型",
                add,
            ));
    }

    let body = if f.profile.models.is_empty() {
        empty_state(f, w)
    } else {
        let row_w = (w - space::HAIR * 2.).max(80.);
        let mut table = col()
            .key("cfg-models-table")
            .w(w)
            .shrink_by(0.)
            .padding(space::HAIR)
            .radius(radius::ELEMENT)
            .fill(c(PANEL))
            .border(space::HAIR, c(EDGE))
            .clip_rounded(radius::ELEMENT);
        for (idx, m) in f.profile.models.iter().enumerate() {
            if idx > 0 {
                table = table.child(widgets::hairline(row_w, HAIRLINE));
            }
            table = table.child(render_row(f, m, idx, w, row_w, managed, has_issue));
        }
        table
    };

    col()
        .key("cfg-models-section")
        .w(w)
        .shrink_by(0.)
        .gap(6.)
        .child(header)
        .child(body)
}
