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

fn checkbox_glyph(size: f32, checked: bool, disabled: bool) -> El {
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

fn checkbox_chip(
    key: String,
    text_val: &'static str,
    checked: bool,
    w: f32,
    managed: bool,
    tip: &'static str,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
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
                    font::BODY,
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
                    font::BODY,
                    if checked { font::MEDIUM } else { font::NORMAL },
                    if checked { INK } else { LESS },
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

fn render_text_fields(modal: &ModelModalState, w: f32, managed: bool) -> El {
    let half = ((w - 8.) * 0.5).max(80.);
    let limit_half = ((w - 12.) * 0.5).max(80.);
    col()
        .w(w)
        .shrink_by(0.)
        .gap(12.)
        .child(
            row()
                .w(w)
                .shrink_by(0.)
                .gap(12.)
                .child(modal_input(
                    "cfg-model-ctx".into(),
                    &modal.context_window_edit,
                    "上下文窗口",
                    "如 128000",
                    limit_half,
                    false,
                    managed,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .and_then(|e| e.model_modal.as_mut())
                            .map(|m| &mut m.context_window_edit)
                    },
                ))
                .child(modal_input(
                    "cfg-model-max-out".into(),
                    &modal.max_output_edit,
                    "最大输出 token",
                    "如 8192",
                    limit_half,
                    false,
                    managed,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .and_then(|e| e.model_modal.as_mut())
                            .map(|m| &mut m.max_output_edit)
                    },
                )),
        )
        .child(
            col()
                .w(w)
                .shrink_by(0.)
                .gap(4.)
                .child(label("能力与输入模态", font::CAPTION, LESS).h(16.))
                .child(
                    row()
                        .w(w)
                        .shrink_by(0.)
                        .gap(8.)
                        .child(checkbox_chip(
                            "cfg-model-vision".into(),
                            "支持视觉",
                            modal.supports_vision,
                            half,
                            managed,
                            "声明模型支持图片输入",
                            |s, _| {
                                if let Some(m) = s
                                    .gen_ui
                                    .editor
                                    .as_mut()
                                    .and_then(|e| e.model_modal.as_mut())
                                {
                                    m.supports_vision = !m.supports_vision;
                                }
                            },
                        ))
                        .child(checkbox_chip(
                            "cfg-model-tools".into(),
                            "支持工具",
                            modal.supports_tools,
                            half,
                            managed,
                            "声明模型支持函数或工具调用",
                            |s, _| {
                                if let Some(m) = s
                                    .gen_ui
                                    .editor
                                    .as_mut()
                                    .and_then(|e| e.model_modal.as_mut())
                                {
                                    m.supports_tools = !m.supports_tools;
                                }
                            },
                        )),
                ),
        )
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

fn render_footer(modal: &ModelModalState, content_w: f32, managed: bool) -> El {
    let mut bar = row()
        .w(content_w)
        .h(FOOTER_H)
        .shrink_by(0.)
        .px(PAD_X)
        .gap(8.)
        .items_center();

    if !managed {
        let reset_btn = el()
            .key("cfg-model-reset")
            .label("恢复默认")
            .button_role()
            .h(28.)
            .px(8.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(caption("恢复默认", font::CAPTION, font::NORMAL, LESS))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                if let Some(m) = s.gen_ui.editor.as_mut().and_then(|e| e.model_modal.as_mut()) {
                    m.reset_defaults();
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
                "设为默认模型",
                font::CAPTION,
                if make_default {
                    font::MEDIUM
                } else {
                    font::NORMAL
                },
                if make_default { INK } else { LESS },
            ))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                if let Some(m) = s.gen_ui.editor.as_mut().and_then(|e| e.model_modal.as_mut()) {
                    m.make_default = !m.make_default;
                }
                tx.instant();
            });
        bar = bar
            .child(paida_ui::hint::<Studio>(
                reset_btn,
                "cfg-model-reset",
                "重置为当前类型的默认参数",
            ))
            .child(default_toggle);
    }

    bar = bar.child(el().grow(1.)).child(
        el().key("cfg-model-cancel")
            .label(if managed { "关闭" } else { "取消" })
            .button_role()
            .h(32.)
            .px(14.)
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .fill(c(CARD))
            .border(space::HAIR, c(EDGE))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(caption(
                if managed { "关闭" } else { "取消" },
                font::CAPTION,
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
        bar = bar.child(
            el().key("cfg-model-save")
                .label("保存")
                .button_role()
                .h(32.)
                .px(16.)
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .fill(c(ACTION.normal))
                .hover(c(ACTION.hover))
                .press(c(ACTION.pressed))
                .cursor(Cursor::Pointer)
                .center()
                .child(caption("保存", font::CAPTION, font::MEDIUM, ON_PRIMARY))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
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
    let is_add = modal.editing_index.is_none();
    let title = if is_add {
        "添加模型"
    } else if managed {
        "查看模型参数"
    } else {
        "编辑模型"
    };

    let dw = (w - 32.).clamp(320., 640.);
    let max_dh = match modal.domain {
        ProviderKind::Text => 440.,
        ProviderKind::Media => 600.,
    };
    let dh = (h - 32.).clamp(280., max_dh);
    let dx = (w - dw) * 0.5;
    let dy = (h - dh) * 0.5;
    let content_w = (dw - space::HAIR * 2.).max(200.);
    let content_h = (dh - space::HAIR * 2.).max(200.);
    let inner_w = (content_w - PAD_X * 2.).max(160.);
    let err_txt_w = (inner_w - 42.).max(60.);
    let err_h = modal
        .error
        .as_deref()
        .map_or(0., |e| estimate_error_h(e, err_txt_w));
    let scroll_h = (content_h - HEADER_H - space::HAIR * 2. - err_h - FOOTER_H).max(80.);

    let mut header = row()
        .w(content_w)
        .h(HEADER_H)
        .shrink_by(0.)
        .px(PAD_X)
        .gap(8.)
        .items_center()
        .child(caption(title, font::SECTION, font::BOLD, INK));
    if managed {
        header = header.child(hints::read_only_badge("cfg-model-readonly"));
    }
    header = header.child(el().grow(1.)).child(ghost_close_btn());

    let id_placeholder = match modal.domain {
        ProviderKind::Text => "如 deepseek-v4.1-flash",
        ProviderKind::Media => "如 flux-pro-1.1 或 kling-v2",
    };

    let mut body_col = col()
        .w(content_w)
        .shrink_by(0.)
        .px(PAD_X)
        .py(14.)
        .gap(12.)
        .child(modal_input(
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
        ))
        .child(modal_input(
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
                    if let Some(m) = s.gen_ui.editor.as_mut().and_then(|e| e.model_modal.as_mut()) {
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
                .child(label("模型类型（图片与视频可同时启用）", font::CAPTION, LESS).h(16.))
                .child(mod_row),
        );
    }

    body_col = match modal.modality {
        ModelModality::Text => body_col.child(render_text_fields(modal, inner_w, managed)),
        ModelModality::Audio => body_col.child(render_audio_fields(modal, inner_w, managed)),
        ModelModality::Image | ModelModality::Video => body_col
            .child(render_caps_grid(modal, inner_w, managed))
            .child(render_advanced_section(modal, inner_w, managed)),
    };

    let scroll_body = col()
        .key("cfg-model-dialog-scroll")
        .size(content_w, scroll_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .child(body_col);

    let mut shell = col()
        .size(content_w, content_h)
        .child(header)
        .child(widgets::hairline(content_w, HAIRLINE))
        .child(scroll_body);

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
            el().w(content_w)
                .h(err_h)
                .shrink_by(0.)
                .px(PAD_X)
                .pb(8.)
                .items_center()
                .child(paida_ui::hint::<Studio>(err_box, "cfg-model-error", err)),
        );
    }

    shell = shell
        .child(widgets::hairline(content_w, HAIRLINE))
        .child(render_footer(modal, content_w, managed));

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
        .fill(c(SCRIM).alpha(appearance::dim(0.58, 0.28)))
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
