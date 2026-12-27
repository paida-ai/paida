//! Centered modal dialog for selecting models from a fetched catalog or plugin directory.
//! Styled strictly with Paida Day/Night `ui/tokens` and self-drawn `paida_ui::glyph` icons.
use super::super::{Form, Studio, widgets};
use paida_generation::{ModelEntry, ModelModality, ProviderKind};
use paida_ui::{
    appearance::{self, Elevation},
    controls::ButtonExt,
    glyph::icon,
    paint::*,
    tokens::*,
};
use rune::{Cursor, El, TextStyle, Tx, col, el, row, text, text_input};

const PAD_X: f32 = 20.;
const HEADER_H: f32 = 56.;
const SEARCH_H: f32 = 34.;
const SEARCH_BLOCK_H: f32 = 46.;
const TABLE_HEAD_H: f32 = 30.;
const ROW_H: f32 = 40.;
const FOOTER_H: f32 = 56.;
const CHECK_COL_W: f32 = 32.;
const CHECK_SIZE: f32 = 16.;
const MODALITY_PILL_W: f32 = 36.;
const ADDED_PILL_W: f32 = 48.;
const CANCEL_W: f32 = 56.;

fn checkbox_box(checked: bool, disabled: bool) -> El {
    let base = el()
        .size(CHECK_SIZE, CHECK_SIZE)
        .shrink_by(0.)
        .radius(radius::CHIP)
        .center();
    if disabled {
        base.fill(c(SLOT))
            .border(space::HAIR, c(EDGE_SOFT))
            .child(icon("check", 11., MUTED))
    } else if checked {
        base.fill(c(ACTION.normal))
            .child(icon("check", 11., ON_PRIMARY))
    } else {
        base.fill(c(PANEL)).border(space::HAIR, c(EDGE_STRONG))
    }
}

fn ghost_close_btn() -> El {
    let btn = el()
        .key("cfg-catalog-close")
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
                edit.cancel_catalog_modal();
            }
            tx.instant();
        });
    paida_ui::hint::<Studio>(btn, "cfg-catalog-close", "关闭")
}

fn modality_pill(key: String, text_val: &'static str) -> El {
    el().key(key)
        .size(MODALITY_PILL_W, 20.)
        .shrink_by(0.)
        .radius(radius::CHIP)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE_SOFT))
        .center()
        .child(caption(text_val, font::DETAIL, font::NORMAL, LESS))
}

fn added_pill(ri: usize) -> El {
    el().key(format!("cfg-catalog-added-{ri}"))
        .size(ADDED_PILL_W, 20.)
        .shrink_by(0.)
        .radius(radius::CHIP)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE_SOFT))
        .center()
        .child(caption("已添加", font::DETAIL, font::NORMAL, MUTED))
}

fn footer_cancel_btn() -> El {
    el().key("cfg-catalog-cancel")
        .label("取消")
        .button_role()
        .size(CANCEL_W, 32.)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .cursor(Cursor::Pointer)
        .center()
        .child(caption("取消", font::CAPTION, font::MEDIUM, INK))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            if let Some(edit) = s.gen_ui.editor.as_mut() {
                edit.cancel_catalog_modal();
            }
            tx.instant();
        })
}

fn confirm_btn_w(selected_n: usize) -> f32 {
    (146. + selected_n.to_string().len() as f32 * 8.).max(156.)
}

fn footer_confirm_btn(selected_n: usize, btn_w: f32) -> El {
    let label_txt = format!("添加勾选的模型 ({selected_n})");
    if selected_n == 0 {
        el().key("cfg-catalog-confirm")
            .label(label_txt.clone())
            .disabled(true)
            .size(btn_w, 32.)
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .fill(c(ACTION.disabled))
            .center()
            .child(caption(
                label_txt,
                font::CAPTION,
                font::MEDIUM,
                LABEL.disabled,
            ))
    } else {
        el().key("cfg-catalog-confirm")
            .label(label_txt.clone())
            .button_role()
            .size(btn_w, 32.)
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .fill(c(ACTION.normal))
            .hover(c(ACTION.hover))
            .press(c(ACTION.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(caption(label_txt, font::CAPTION, font::MEDIUM, ON_PRIMARY))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                let added = s
                    .gen_ui
                    .editor
                    .as_mut()
                    .map_or(0, Form::commit_catalog_modal);
                if added > 0 {
                    s.commit_models_feedback(format!("已添加 {added} 个模型"), tx);
                } else if let Some(edit) = &s.gen_ui.editor
                    && edit.catalog_modal.is_some()
                    && !edit.status.is_empty()
                {
                    s.gen_ui.toasts.push_now(
                        super::toast::ToastKind::Error,
                        edit.status.clone(),
                        None,
                    );
                }
                tx.instant();
            })
    }
}

pub(super) fn render(f: &Form, w: f32, h: f32, managed: bool) -> El {
    let modal = f
        .catalog_modal
        .as_ref()
        .expect("catalog modal must be present");

    let dw = (w - 32.).clamp(320., 620.);
    let dh = (h - 32.).clamp(280., 540.);
    let dx = (w - dw) * 0.5;
    let dy = (h - dh) * 0.5;
    let content_w = (dw - space::HAIR * 2.).max(200.);
    let content_h = (dh - space::HAIR * 2.).max(200.);
    let row_inner_w = (content_w - PAD_X * 2.).max(160.);
    let id_col_w = ((row_inner_w - CHECK_COL_W) * 0.48).floor().max(80.);
    let name_col_w = (row_inner_w - CHECK_COL_W - id_col_w).max(60.);
    let scroll_h =
        (content_h - HEADER_H - SEARCH_BLOCK_H - TABLE_HEAD_H - space::HAIR * 2. - FOOTER_H)
            .max(60.);

    let show_media_modality = f.domain == ProviderKind::Media;
    let filtered: Vec<(String, String, bool, bool, Vec<&'static str>)> = modal
        .filtered()
        .into_iter()
        .map(|row| {
            let checked = row.already_added || modal.selected.contains(&row.id);
            let modalities = show_media_modality
                .then(|| {
                    row.discovered_entry
                        .as_ref()
                        .filter(|e| e.modality != ModelModality::Text)
                        .map(ModelEntry::media_modality_labels)
                })
                .flatten()
                .unwrap_or_default();
            (
                row.id.clone(),
                row.display_name.clone(),
                row.already_added,
                checked,
                modalities,
            )
        })
        .collect();
    let filtered_len = filtered.len();
    let selected_n = modal.selected_count();

    let title = if modal.package.is_some() {
        "导入 ComfyUI 模型包"
    } else {
        "选择要添加的模型"
    };
    let header = row()
        .w(content_w)
        .h(HEADER_H)
        .shrink_by(0.)
        .px(PAD_X)
        .pt(16.)
        .pb(12.)
        .items_center()
        .child(caption(title, font::TITLE, font::BOLD, INK))
        .child(el().grow(1.))
        .child(ghost_close_btn());

    let search_border = if modal.query.focused {
        EDGE_STRONG
    } else {
        EDGE
    };
    let search_bar = el()
        .w(content_w)
        .h(SEARCH_BLOCK_H)
        .shrink_by(0.)
        .px(PAD_X)
        .pb(12.)
        .child(
            row()
                .w(row_inner_w)
                .h(SEARCH_H)
                .px(10.)
                .gap(8.)
                .items_center()
                .radius(radius::ELEMENT)
                .fill(c(INPUT))
                .border(space::HAIR, c(search_border))
                .child(icon("search", 14., MUTED).shrink_by(0.))
                .child(
                    text_input(&modal.query, TextStyle::new(font::BODY, font::NORMAL))
                        .key("cfg-catalog-search")
                        .label("搜索模型 ID 或显示名称")
                        .on_edit_opt(|s: &mut Studio| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .and_then(|e| e.catalog_modal.as_mut())
                                .map(|m| &mut m.query)
                        })
                        .single_line()
                        .color(c(INK))
                        .placeholder("搜索模型 ID 或显示名称", c(PLACEHOLDER))
                        .caret(c(BLUE), c(SELECTION))
                        .size((row_inner_w - 42.).max(60.), 19.),
                ),
        );

    let table_head = row()
        .w(content_w)
        .h(TABLE_HEAD_H)
        .shrink_by(0.)
        .px(PAD_X)
        .items_center()
        .child(el().size(CHECK_COL_W, 16.).shrink_by(0.))
        .child(
            caption("模型 ID", font::CAPTION, font::MEDIUM, MUTED)
                .size(id_col_w, 16.)
                .shrink_by(0.),
        )
        .child(
            caption("显示名称", font::CAPTION, font::MEDIUM, MUTED)
                .size(name_col_w, 16.)
                .shrink_by(0.),
        );

    let mut list = col()
        .key("cfg-catalog-scroll")
        .size(content_w, scroll_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.);

    if filtered.is_empty() {
        list = list.child(el().size(content_w, scroll_h).center().child(label(
            "没有匹配的模型",
            font::BODY,
            MUTED,
        )));
    } else {
        for (ri, (id, display_name, already_added, checked, modalities)) in
            filtered.into_iter().enumerate()
        {
            if ri > 0 {
                list = list.child(widgets::hairline(content_w, HAIRLINE));
            }
            let pills_w = modalities.len() as f32 * (MODALITY_PILL_W + 8.)
                + if already_added { ADDED_PILL_W + 8. } else { 0. };
            let name_txt_w = if pills_w > 0. {
                // Account for `el().grow(1.)` gap plus trailing pills and safety margin.
                (name_col_w - pills_w - 16.).max(32.)
            } else {
                name_col_w
            };
            let mut right_col = row()
                .size(name_col_w, ROW_H)
                .shrink_by(0.)
                .gap(8.)
                .items_center()
                .child(
                    label(
                        display_name.clone(),
                        font::BODY,
                        if already_added { MUTED } else { SECONDARY },
                    )
                    .size(name_txt_w, 18.)
                    .shrink_by(0.)
                    .truncate(),
                );
            if !modalities.is_empty() || already_added {
                right_col = right_col.child(el().grow(1.));
            }
            for (mi, tag) in modalities.into_iter().enumerate() {
                let key = if mi == 0 {
                    format!("cfg-catalog-modality-{ri}")
                } else {
                    format!("cfg-catalog-modality-{ri}-{mi}")
                };
                right_col = right_col.child(modality_pill(key, tag));
            }
            if already_added {
                right_col = right_col.child(added_pill(ri));
            }

            let row_key = format!("cfg-catalog-row-{ri}");
            let base = row()
                .key(row_key)
                .w(content_w)
                .h(ROW_H)
                .shrink_by(0.)
                .px(PAD_X)
                .items_center()
                .child(
                    el().size(CHECK_COL_W, ROW_H)
                        .shrink_by(0.)
                        .items_center()
                        .justify_start()
                        .child(checkbox_box(checked, already_added)),
                )
                .child(
                    el().size(id_col_w, ROW_H)
                        .shrink_by(0.)
                        .pr(10.)
                        .items_center()
                        .child(
                            text(id.clone())
                                .font(TextStyle::new(font::BODY, font::NORMAL).mono())
                                .color(c(if already_added { MUTED } else { INK }))
                                .size((id_col_w - 10.).max(40.), 18.)
                                .truncate(),
                        ),
                )
                .child(right_col);

            let row_el = if already_added {
                base.label(format!("{id}（已添加）")).disabled(true)
            } else {
                let toggle_id = id.clone();
                base.label(format!(
                    "{} {display_name}",
                    if checked { "取消勾选" } else { "勾选" }
                ))
                .button_role()
                .a11y_selected(checked)
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Some(m) = s
                        .gen_ui
                        .editor
                        .as_mut()
                        .and_then(|e| e.catalog_modal.as_mut())
                    {
                        m.toggle(&toggle_id);
                    }
                    tx.instant();
                })
            };
            list = list.child(row_el);
        }
    }

    let confirm_w = confirm_btn_w(selected_n);
    let count_txt = format!("{filtered_len} 个结果，已勾选 {selected_n} 个");
    let count_budget = (content_w - PAD_X * 2. - CANCEL_W - confirm_w - 24.).max(0.);
    let footer = row()
        .w(content_w)
        .h(FOOTER_H)
        .shrink_by(0.)
        .px(PAD_X)
        .gap(8.)
        .items_center()
        .child(
            label(count_txt, font::CAPTION, LESS)
                .key("cfg-catalog-count")
                .size(count_budget, 16.)
                .truncate(),
        )
        .child(el().grow(1.))
        .child(footer_cancel_btn())
        .child(footer_confirm_btn(selected_n, confirm_w));

    let mut content = col().size(content_w, content_h).child(header);
    if let Some(package) = &modal.package {
        content = content.child(package.content(
            f,
            content_w,
            content_h - HEADER_H,
            managed,
            footer_cancel_btn(),
        ));
    } else {
        content = content
            .child(search_bar)
            .child(table_head)
            .child(widgets::hairline(content_w, HAIRLINE))
            .child(list)
            .child(widgets::hairline(content_w, HAIRLINE))
            .child(footer);
    }
    let dialog = el()
        .key("cfg-catalog-dialog")
        .role("dialog")
        .label(title)
        .modal(true, |s: &mut Studio| {
            if let Some(edit) = s.gen_ui.editor.as_mut() {
                edit.cancel_catalog_modal();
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
        .child(content);

    let scrim = el()
        .key("cfg-catalog-scrim")
        .size(w, h)
        .absolute(0., 0.)
        .hit()
        .on_wheel(|_: &mut Studio, _, _| true)
        .fill(c(SCRIM).alpha(appearance::dim(0.58, 0.28)))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            if let Some(edit) = s.gen_ui.editor.as_mut() {
                edit.cancel_catalog_modal();
            }
            tx.instant();
        });

    el().key("cfg-catalog-overlay")
        .size(w, h)
        .absolute(0., 0.)
        .child(scrim)
        .child(dialog.absolute(dx, dy))
}
