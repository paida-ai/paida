//! Centered modal dialog for adding, editing, or read-only inspecting a model entry.
//! Uses explicit Save/Cancel (no autosave while editing), Paida Day/Night tokens,
//! and self-drawn icons exclusively.
use super::super::{Form, Studio, widgets};
use super::hints;
use super::model_dialog_media::{READONLY_TIP, modal_input, render_advanced_section, seg_btn};
use super::state::ModelModalState;
use paida_generation::{Capability, ModelModality, ProviderKind};
use paida_ui::{
    appearance::{self, Elevation},
    controls::ButtonExt,
    glyph::icon,
    paint::*,
    tokens::*,
};
use rune::{Color, Cursor, El, Tx, col, el, row};

const PAD_X: f32 = 20.;
const HEADER_H: f32 = 50.;
const FOOTER_H: f32 = 56.;

pub(super) fn checkbox_glyph(size: f32, checked: bool, disabled: bool) -> El {
    let base = el()
        .size(size, size)
        .shrink_by(0.)
        .radius(radius::CHIP)
        .center();
    if disabled {
        if checked {
            base.fill(c(SLOT))
                .border(space::HAIR, c(EDGE_SOFT))
                .child(icon("check", 10., MUTED))
        } else {
            base.fill(c(INPUT)).border(space::HAIR, c(EDGE_SOFT))
        }
    } else if checked {
        base.fill(c(ACTION.normal))
            .child(icon("check", 11., ON_PRIMARY))
    } else {
        base.fill(c(PANEL)).border(space::HAIR, c(EDGE_STRONG))
    }
}

pub(super) fn checkbox_chip(
    key: String,
    text_val: &'static str,
    checked: bool,
    w: f32,
    managed: bool,
    tip: &'static str,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let language = !key.starts_with("cfg-model-cap-");
    let label_font = if !language { font::BODY } else { font::CONTROL };
    let base = if managed {
        row()
            .key(key.clone())
            .label(format!("{text_val}（只读）"))
            .disabled(true)
            .a11y_selected(checked)
            .size(w, 32.)
            .shrink_by(0.)
            .px(10.)
            .gap(8.)
            .items_center()
            .radius(radius::ELEMENT)
            .fill(if checked { c(CARD) } else { Color::TRANSPARENT })
            .border(space::HAIR, c(EDGE_SOFT))
            .child(checkbox_glyph(16., checked, true))
            .child(
                caption(
                    text_val,
                    label_font,
                    if checked { font::MEDIUM } else { font::NORMAL },
                    if checked { MUTED } else { DISABLED },
                )
                .truncate(),
            )
    } else {
        row()
            .key(key.clone())
            .label(text_val)
            .button_role()
            .a11y_selected(checked)
            .size(w, 32.)
            .shrink_by(0.)
            .px(10.)
            .gap(8.)
            .items_center()
            .radius(radius::ELEMENT)
            .fill(if checked {
                c(SELECTED)
            } else {
                Color::TRANSPARENT
            })
            .border(space::HAIR, c(if checked { EDGE_STRONG } else { EDGE }))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .child(checkbox_glyph(16., checked, false))
            .child(
                caption(
                    text_val,
                    label_font,
                    if checked { font::MEDIUM } else { font::NORMAL },
                    if checked || language { INK } else { LESS },
                )
                .truncate(),
            )
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                act(s, tx);
                tx.instant();
            })
    };
    paida_ui::hint::<Studio>(base, &key, if managed { READONLY_TIP } else { tip })
}

fn ghost_close_btn() -> El {
    let btn = el()
        .key("cfg-model-close-x")
        .label("关闭")
        .button_role()
        .size(28., 28.)
        .shrink_by(0.)
        .radius(radius::SMALL)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .cursor(Cursor::Pointer)
        .center()
        .child(icon("close", 15., LESS))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            if let Some(edit) = s.gen_ui.editor.as_mut() {
                edit.cancel_model_modal();
            }
            tx.instant();
        });
    paida_ui::hint::<Studio>(btn, "cfg-model-close-x", "关闭")
}

fn render_caps_grid(modal: &ModelModalState, w: f32, managed: bool) -> El {
    let caps = modal.visible_caps();
    let cols = if modal.modality == ModelModality::Audio {
        3
    } else {
        2
    };
    let cell_w = ((w - (cols - 1) as f32 * 8.) / cols as f32).max(70.);
    let mut grid = col()
        .w(w)
        .shrink_by(0.)
        .gap(4.)
        .child(label("支持能力", font::CAPTION, LESS).h(16.));
    let mut row_idx = 0;
    while row_idx * cols < caps.len() {
        let mut line = row().w(w).shrink_by(0.).gap(8.);
        for col_off in 0..cols {
            let ci = row_idx * cols + col_off;
            if let Some(&cap) = caps.get(ci) {
                let on = modal.capabilities.contains(&cap);
                line = line.child(checkbox_chip(
                    format!("cfg-model-cap-{ci}"),
                    cap.label(),
                    on,
                    cell_w,
                    managed,
                    cap.label(),
                    move |s, _| {
                        if let Some(m) = s
                            .gen_ui
                            .editor
                            .as_mut()
                            .and_then(|e| e.model_modal.as_mut())
                        {
                            m.toggle_capability(cap);
                        }
                    },
                ));
            }
        }
        grid = grid.child(line);
        row_idx += 1;
    }
    grid
}

fn render_audio_fields(modal: &ModelModalState, w: f32, managed: bool) -> El {
    let allows_dur = modal
        .capabilities
        .iter()
        .any(|c| matches!(c, Capability::Music | Capability::SoundEffect));
    let mut block = col()
        .w(w)
        .shrink_by(0.)
        .gap(12.)
        .child(render_caps_grid(modal, w, managed))
        .child(modal_input(
            "cfg-model-voices".into(),
            &modal.voices_edit,
            "音色列表（逗号分隔）",
            "如 bright, calm, warm",
            w,
            false,
            managed,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                    .map(|m| &mut m.voices_edit)
            },
        ));
    if allows_dur {
        block = block.child(modal_input(
            "cfg-model-durations".into(),
            &modal.durations_edit,
            "时长秒数（逗号分隔，1–600）",
            "如 5, 10, 30",
            w,
            false,
            managed,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                    .map(|m| &mut m.durations_edit)
            },
        ));
    }
    block
}

fn render_footer(modal: &ModelModalState, content_w: f32, managed: bool, compact: bool) -> El {
    let language = modal.domain == ProviderKind::Text;
    let tight = content_w < 426.;
    let mut bar = row()
        .w(content_w)
        .h(if language && !compact {
            metrics::MODEL_DIALOG_FOOTER
        } else {
            FOOTER_H
        })
        .shrink_by(0.)
        .pb(if language && !compact { space::LG } else { 0. })
        .px(if tight {
            space::XS
        } else if language {
            space::MD
        } else {
            PAD_X
        })
        .gap(if tight { space::XXS } else { space::XS })
        .items_center();

    if !managed {
        let reset_text = if modal.domain == ProviderKind::Text {
            "重置表单"
        } else {
            "恢复默认"
        };
        let reset_btn = el()
            .key("cfg-model-reset")
            .label(reset_text)
            .button_role()
            .h(28.)
            .px(if language { 0. } else { space::XS })
            .shrink_by(0.)
            .radius(radius::SMALL)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(caption(
                reset_text,
                if language && !tight {
                    font::CONTROL
                } else {
                    font::CAPTION
                },
                font::NORMAL,
                LESS,
            ))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                if let Some(m) = s
                    .gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                {
                    m.reset_defaults();
                    tx.blur();
                }
                tx.instant();
            });
        let make_default = modal.make_default;
        let default_toggle = row()
            .key("cfg-model-make-default")
            .label("设为默认模型")
            .button_role()
            .a11y_selected(make_default)
            .h(28.)
            .px(8.)
            .gap(6.)
            .shrink_by(0.)
            .items_center()
            .radius(radius::SMALL)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .child(checkbox_glyph(14., make_default, false))
            .child(caption(
                if tight {
                    "默认"
                } else {
                    "设为默认模型"
                },
                font::CAPTION,
                if make_default {
                    font::MEDIUM
                } else {
                    font::NORMAL
                },
                if make_default { INK } else { LESS },
            ))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                if let Some(m) = s
                    .gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                {
                    m.make_default = !m.make_default;
                }
                tx.instant();
            });
        if modal.flow.is_none() {
            bar = bar.child(paida_ui::hint::<Studio>(
                reset_btn,
                "cfg-model-reset",
                "重置为当前类型的默认参数",
            ));
        }
        bar = bar.child(default_toggle);
    }

    bar = bar.child(el().grow(1.)).child(
        el().key("cfg-model-cancel")
            .label(if managed { "关闭" } else { "取消" })
            .button_role()
            .h(32.)
            .px(14.)
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .fill(if language {
                Color::TRANSPARENT
            } else {
                c(CARD)
            })
            .border(
                space::HAIR,
                if language {
                    Color::TRANSPARENT
                } else {
                    c(EDGE)
                },
            )
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(caption(
                if managed { "关闭" } else { "取消" },
                if language {
                    font::CONTROL
                } else {
                    font::CAPTION
                },
                font::MEDIUM,
                INK,
            ))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                if let Some(edit) = s.gen_ui.editor.as_mut() {
                    edit.cancel_model_modal();
                }
                tx.instant();
            }),
    );

    if !managed {
        let save_name = if modal.flow.as_ref().is_some_and(|flow| flow.only_drafts()) {
            "保存草稿"
        } else {
            "保存"
        };
        bar = bar.child(
            el().key("cfg-model-save")
                .label(save_name)
                .button_role()
                .h(32.)
                .px(if language { space::SM } else { space::MD })
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .fill(c(ACTION.normal))
                .hover(c(ACTION.hover))
                .press(c(ACTION.pressed))
                .cursor(Cursor::Pointer)
                .center()
                .child(caption(
                    save_name,
                    if language {
                        font::CONTROL
                    } else {
                        font::CAPTION
                    },
                    font::MEDIUM,
                    ON_PRIMARY,
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    if s.session.services.managed || s.session.services.issue.is_some() {
                        return;
                    }
                    let outcome = s.gen_ui.editor.as_mut().and_then(|edit| {
                        let is_new = edit
                            .model_modal
                            .as_ref()
                            .is_some_and(|m| m.editing_index.is_none());
                        edit.commit_model_modal().ok().map(|id| (is_new, id))
                    });
                    if let Some((is_new, id)) = outcome {
                        let msg = if is_new {
                            format!("已添加模型 {id}")
                        } else {
                            format!("已更新模型 {id}")
                        };
                        s.commit_models_feedback(msg, tx);
                    }
                    tx.instant();
                }),
        );
    }
    bar
}

fn estimate_error_h(err: &str, text_w: f32) -> f32 {
    let est_w = err.chars().fold(0.0_f32, |acc, ch| {
        acc + if ch.is_ascii() { 7.0 } else { 12.5 }
    });
    let lines = (est_w / text_w.max(80.)).ceil().clamp(1., 5.);
    lines * 16. + 24.
}

pub(super) fn render(f: &Form, w: f32, h: f32, managed: bool) -> El {
    let modal = f.model_modal.as_ref().expect("model modal must be present");
    let tela = modal.active_tela();
    let is_add = modal.editing_index.is_none();
    let title = if is_add && modal.tela.is_some() {
        "添加 Tela 模型"
    } else if is_add && modal.flow.is_some() {
        "添加 ComfyUI 模型"
    } else if is_add {
        "添加模型"
    } else if managed {
        "查看模型参数"
    } else if modal.domain == ProviderKind::Text {
        "编辑模型配置"
    } else {
        "编辑模型"
    };

    let title = if (modal.flow.is_some() || tela.is_some()) && !is_add {
        let label = modal.label_edit.text.trim();
        let name = if label.is_empty() {
            modal.id_edit.text.trim()
        } else {
            label
        };
        if name.is_empty() {
            title.to_owned()
        } else {
            format!("{title} · {name}")
        }
    } else {
        title.to_owned()
    };
    let language = modal.domain == ProviderKind::Text;
    let max_w = if language {
        metrics::MODEL_DIALOG_WIDTH
    } else if modal.flow.is_some() || tela.is_some() {
        744.
    } else {
        640.
    };
    let dw = (w - space::XXL).clamp(320., max_w);
    let max_dh = match modal.domain {
        ProviderKind::Text if modal.show_advanced => metrics::MODEL_DIALOG_EXPANDED,
        ProviderKind::Text => metrics::MODEL_DIALOG_COMPACT,
        ProviderKind::Media if modal.flow.is_some() || tela.is_some() => 716.,
        ProviderKind::Media => 600.,
    };
    let dh = (h - 32.).clamp(280., max_dh);
    let dx = (w - dw) * 0.5;
    let dy = (h - dh) * 0.5;
    let content_w = (dw - space::HAIR * 2.).max(200.);
    let content_h = (dh - space::HAIR * 2.).max(200.);
    let pad = if language { space::MD } else { PAD_X };
    let inner_w = (content_w - 2. * pad - if language { space::MD } else { 0. }).max(160.);
    let err_txt_w = (inner_w - 42.).max(60.);
    let err_h = modal
        .error
        .as_deref()
        .map_or(0., |e| estimate_error_h(e, err_txt_w));
    let smart_h = if language {
        metrics::HIT
    } else if tela.is_some() {
        super::tela::TABS_H
    } else if modal.flow.is_some() {
        super::workflow::TABS_H
    } else {
        0.
    };
    let compact = language && h < 620.;
    let footer_h = if language && !compact {
        metrics::MODEL_DIALOG_FOOTER
    } else {
        FOOTER_H
    };
    let scroll_h = (content_h - HEADER_H - smart_h - space::HAIR * 2. - err_h - footer_h).max(80.);

    let mut header = row()
        .w(content_w)
        .h(HEADER_H)
        .shrink_by(0.)
        .px(pad)
        .gap(space::XS)
        .items_center()
        .child(
            caption(title.clone(), font::SECTION, font::BOLD, INK)
                .max_w((inner_w - if managed { 144. } else { 48. }).max(48.))
                .truncate(),
        );
    if managed {
        header = header.child(hints::read_only_badge("cfg-model-readonly"));
    }
    header = header.child(el().grow(1.)).child(ghost_close_btn());

    let id_placeholder = match modal.domain {
        ProviderKind::Text => "如 deepseek-v4.1-flash",
        ProviderKind::Media if modal.tela.is_some() => "填写 Tela 目录中的模型 ID",
        ProviderKind::Media if modal.flow.is_some() => "如 h3-singularity-v3",
        ProviderKind::Media => "如 flux-pro-1.1 或 kling-v2",
    };

    let mut body_col = col()
        .w(content_w)
        .shrink_by(0.)
        .px(pad)
        .py(if compact { space::XS } else { 14. })
        .gap(if language && modal.show_advanced {
            space::LG
        } else {
            space::SM
        });
    let flow = modal.flow.as_ref();
    if let Some(editor) = flow.filter(|flow| !flow.show_basic()) {
        body_col = body_col.child(super::workflow::page(f, editor, inner_w, managed));
    } else if let Some(editor) = tela.filter(|editor| !editor.show_basic()) {
        body_col = body_col.child(super::tela::page(f, editor, inner_w, managed));
    } else {
        if let Some(help) = super::text_dialog::smart_help(modal, inner_w) {
            body_col = body_col.child(help);
        }
        let id_field =
            if !managed && flow.is_some_and(|flow| flow.has_persisted() || flow.has_variants()) {
                hints::readonly_field_box(
                    "cfg-model-id".into(),
                    "模型 ID",
                    &modal.id_edit.text,
                    id_placeholder,
                    inner_w,
                    32.,
                    "已保存的工作流按这个模型 ID 定位。需要另一 ID 时请添加模型。",
                )
            } else {
                modal_input(
                    "cfg-model-id".into(),
                    &modal.id_edit,
                    "模型 ID",
                    id_placeholder,
                    inner_w,
                    true,
                    managed,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .and_then(|e| e.model_modal.as_mut())
                            .map(|m| &mut m.id_edit)
                    },
                )
            };
        body_col = body_col.child(id_field).child(modal_input(
            "cfg-model-label".into(),
            &modal.label_edit,
            "显示名称（可选）",
            "留空则沿用模型 ID",
            inner_w,
            false,
            managed,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .and_then(|e| e.model_modal.as_mut())
                    .map(|m| &mut m.label_edit)
            },
        ));

        if let Some(editor) = flow {
            body_col = body_col.child(super::workflow::basic_summary(f, editor, inner_w, managed));
        }
        if modal.tela.is_some() && modal.modality.is_picture() {
            body_col = body_col.child(super::tela::picker(tela.is_some(), inner_w, managed));
        }
        if let Some(editor) = tela {
            body_col = body_col.child(super::tela::basic(f, editor, inner_w));
        } else if flow
            .is_none_or(|flow| !is_add && !flow.has_variants() && f.profile.workflow.is_some())
        {
            if modal.domain == ProviderKind::Media {
                let mod_w = ((inner_w - 16.) / 3.).max(64.);
                let mut mod_row = row().w(inner_w).shrink_by(0.).gap(8.);
                for (mi, (modality, active, tip)) in [
                    (
                        ModelModality::Image,
                        modal.has_image_caps(),
                        "启用图片能力（可与视频同时开启）",
                    ),
                    (
                        ModelModality::Video,
                        modal.has_video_caps(),
                        "启用视频能力（可与图片同时开启）",
                    ),
                    (
                        ModelModality::Audio,
                        modal.modality == ModelModality::Audio,
                        "独立音频模型（与图片、视频能力隔离）",
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    mod_row = mod_row.child(seg_btn(
                        format!("cfg-model-mod-{mi}"),
                        modality.label(),
                        active,
                        mod_w,
                        managed,
                        tip,
                        move |s, _| {
                            if let Some(m) = s
                                .gen_ui
                                .editor
                                .as_mut()
                                .and_then(|e| e.model_modal.as_mut())
                            {
                                m.toggle_media_modality(modality);
                            }
                        },
                    ));
                }
                body_col = body_col.child(
                    col()
                        .w(inner_w)
                        .shrink_by(0.)
                        .gap(4.)
                        .child(
                            label("模型类型（图片与视频可同时启用）", font::CAPTION, LESS).h(16.),
                        )
                        .child(mod_row),
                );
            }

            body_col = match modal.modality {
                ModelModality::Text => body_col.child(super::text_dialog::text_fields(
                    modal, inner_w, managed, compact,
                )),
                ModelModality::Audio => {
                    body_col.child(render_audio_fields(modal, inner_w, managed))
                }
                ModelModality::Image | ModelModality::Video => body_col
                    .child(render_caps_grid(modal, inner_w, managed))
                    .child(render_advanced_section(modal, inner_w, managed)),
            };
        }
    }

    let scroll_key = if let Some(editor) = tela {
        editor.scroll_key()
    } else {
        flow.map_or(
            "cfg-model-dialog-scroll",
            super::workflow::Editor::scroll_key,
        )
    };
    let scroll_body = col()
        .key(scroll_key)
        .size(content_w, scroll_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .child(body_col);

    let mut shell = col()
        .size(content_w, content_h)
        .child(header)
        .child(widgets::hairline(
            content_w,
            if language { MENU } else { HAIRLINE },
        ));
    if language {
        shell = shell.child(super::text_dialog::smart(modal, content_w, managed));
    }
    if let Some(editor) = flow {
        shell = shell.child(super::workflow::tabs(editor, content_w, pad));
    }
    if let Some(editor) = tela {
        shell = shell.child(super::tela::tabs(editor, content_w, pad));
    }
    shell = shell.child(scroll_body);

    if let Some(err) = modal.error.as_deref() {
        let err_box = row()
            .key("cfg-model-error")
            .w(inner_w)
            .min_h(32.)
            .px(10.)
            .py(7.)
            .gap(6.)
            .items_center()
            .radius(radius::ELEMENT)
            .fill(c(DANGER_BG))
            .border(space::HAIR, c(DANGER))
            .child(icon("warning", 14., DANGER).shrink_by(0.))
            .child(label(err, font::CAPTION, DANGER).w(err_txt_w).wrap());
        shell = shell.child(
            el().key("cfg-model-error-row")
                .w(content_w)
                .h(err_h)
                .shrink_by(0.)
                .px(PAD_X)
                .pb(8.)
                .items_center()
                .child(paida_ui::hint::<Studio>(err_box, "cfg-model-error", err)),
        );
    }

    shell = shell
        .child(widgets::hairline(
            content_w,
            if language { MENU } else { HAIRLINE },
        ))
        .child(render_footer(modal, content_w, managed, compact));

    let dialog = el()
        .key("cfg-model-dialog")
        .role("dialog")
        .label(title)
        .modal(true, |s: &mut Studio| {
            if let Some(edit) = s.gen_ui.editor.as_mut() {
                edit.cancel_model_modal();
            }
        })
        .hit()
        .on_press(|_: &mut Studio, _: &mut Tx| {})
        .size(dw, dh)
        .padding(space::HAIR)
        .radius(radius::TILE)
        .fill(c(MENU))
        .border(space::HAIR, c(OUTLINE))
        .elevation(WINDOW_SHADOW)
        .clip_rounded(radius::TILE)
        .child(shell);

    let scrim = el()
        .key("cfg-model-scrim")
        .size(w, h)
        .absolute(0., 0.)
        .hit()
        .on_wheel(|_: &mut Studio, _, _| true)
        .backdrop_blur(if language {
            metrics::MODEL_SCRIM_BLUR
        } else {
            0.
        })
        .fill(c(SCRIM).alpha(if language {
            appearance::dim(0.58, 0.55)
        } else {
            appearance::dim(0.58, 0.28)
        }))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            if let Some(edit) = s.gen_ui.editor.as_mut() {
                edit.cancel_model_modal();
            }
            tx.instant();
        });

    el().key("cfg-model-overlay")
        .size(w, h)
        .absolute(0., 0.)
        .child(scrim)
        .child(dialog.absolute(dx, dy))
}
